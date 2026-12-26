//! One connection, one question. The port loop alone owns this state.
//! A worker sends back bounded text. A client gets it a part at a time.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use sumi_abi::Error;
use sumi_proto::header::set_txid;
use sumi_proto::web::{ANSWER_MAX, ASK, Ask, NEXT, Next, Part, REPLY_MAX, TEXT_MAX, Why};
use sumi_proto::{BAD_MESSAGE, BUSY, HEADER_LEN, Header, OK, Status, UNSUPPORTED, from_error};

use crate::Limits;
use crate::worker::{Answer, Cancel, Work};

const INVALID: Status = from_error(Error::Invalid);
// A finished answer takes at most 256 KiB. Even if nobody takes the
// answers from the connections below, at most 4 MiB waits here.
const CONNECTIONS: usize = 16;
const PER_USER: usize = 8;
const WORKERS: usize = 4;
const WORKERS_PER_USER: usize = 2;
const UNREAD: Duration = Duration::from_secs(60);

/// In order. If a reply fails, the connection closes and the loop
/// cancels a worker it has yet to start.
pub enum Act {
    Reply { conn: u64, bytes: Vec<u8> },
    Start(Work),
    Break(Arc<Cancel>),
    Log(&'static str),
}

struct Client {
    uid: u32,
    state: State,
}

enum State {
    New,
    Waiting {
        cancel: Arc<Cancel>,
        next: Option<Header>,
        until: Instant,
    },
    Ready {
        text: Box<str>,
        offset: usize,
        cut: bool,
        until: Instant,
    },
    Failed(Why),
    Done,
}

impl State {
    fn deadline(&self) -> Option<Instant> {
        match self {
            Self::Waiting { until, .. } | Self::Ready { until, .. } => Some(*until),
            _ => None,
        }
    }

    fn next(&mut self, conn: u64, header: Header) -> Option<Act> {
        let part = match self {
            Self::Waiting { next, .. } if next.is_none() => {
                *next = Some(header);
                return None;
            }
            Self::Ready { text, offset, .. } if *offset < text.len() => {
                let end = text.floor_char_boundary(*offset + TEXT_MAX);
                let part = Part::Text(text[*offset..end].to_owned());
                *offset = end;
                part
            }
            Self::Ready { cut, .. } => {
                let part = Part::End { cut: *cut };
                *self = Self::Done;
                part
            }
            Self::Failed(why) => {
                let part = Part::Failed(why.clone());
                *self = Self::Done;
                part
            }
            _ => return Some(bare(conn, header, INVALID)),
        };
        let mut bytes = vec![0; REPLY_MAX];
        // An invalid failure detail must never become an empty OK reply.
        let Ok(n) = part.encode(&mut bytes) else {
            return Some(bare(conn, header, BAD_MESSAGE));
        };
        bytes.truncate(n);
        let _ = set_txid(&mut bytes, header.txid);
        Some(Act::Reply { conn, bytes })
    }
}

/// A connection number is never reused. Closing a connection can leave
/// the worker in a DNS lookup. It counts until it reports its end.
#[derive(Default)]
pub struct Questions {
    clients: BTreeMap<u64, Client>,
    workers: BTreeMap<u64, u32>,
}

impl Questions {
    /// Only the share depends on uid.
    pub fn open(&mut self, conn: u64, uid: u32) -> Result<(), Status> {
        if self.clients.len() >= CONNECTIONS
            || self.clients.values().filter(|c| c.uid == uid).count() >= PER_USER
        {
            return Err(BUSY);
        }
        self.clients.insert(
            conn,
            Client {
                uid,
                state: State::New,
            },
        );
        Ok(())
    }

    pub fn closed(&mut self, conn: u64) -> Vec<Act> {
        let mut acts = Vec::new();
        if let Some(Client {
            state: State::Waiting { cancel, .. },
            ..
        }) = self.clients.remove(&conn)
        {
            cancel.stop();
            acts.push(Act::Break(cancel));
            acts.push(Act::Log("webd: cancelled"));
        }
        acts
    }

    pub fn request(&mut self, conn: u64, msg: &[u8], handles: bool, now: Instant) -> Vec<Act> {
        let mut acts = Vec::new();
        let (Ok(header), Some(client)) = (Header::decode(msg), self.clients.get_mut(&conn)) else {
            return acts;
        };
        if header.txid == 0 || header.status != OK {
            return acts;
        }
        let status = match header.ordinal {
            _ if handles || header.flags != 0 => BAD_MESSAGE,
            ASK if !matches!(client.state, State::New) => INVALID,
            ASK => {
                let Ok(what) = Ask::decode(msg) else {
                    return vec![bare(conn, header, BAD_MESSAGE)];
                };
                let uid = client.uid;
                let mine = self.workers.values().filter(|&&u| u == uid).count();
                if self.workers.len() >= WORKERS || mine >= WORKERS_PER_USER {
                    return vec![bare(conn, header, BUSY)];
                }
                let cancel = Arc::new(Cancel::default());
                let until = now + Limits::default().all;
                client.state = State::Waiting {
                    cancel: cancel.clone(),
                    next: None,
                    until,
                };
                self.workers.insert(conn, uid);
                return vec![
                    bare(conn, header, OK),
                    Act::Start(Work {
                        conn,
                        what,
                        until,
                        cancel,
                    }),
                ];
            }
            NEXT if Next::decode(msg).is_err() => BAD_MESSAGE,
            NEXT => {
                acts.extend(client.state.next(conn, header));
                return acts;
            }
            _ => UNSUPPORTED,
        };
        acts.push(bare(conn, header, status));
        acts
    }

    /// The worker has ended, including one that could not start.
    pub fn ended(&mut self, conn: u64, answer: Answer, now: Instant) -> Vec<Act> {
        self.workers.remove(&conn);
        let Some(client) = self.clients.get_mut(&conn) else {
            return Vec::new();
        };
        let State::Waiting { next, until, .. } = client.state else {
            return Vec::new();
        };
        client.state = match answer {
            _ if now >= until => State::Failed(Why::Silent),
            Ok((text, cut)) if text.len() <= ANSWER_MAX => State::Ready {
                text: text.into_boxed_str(),
                offset: 0,
                cut,
                until: now + UNREAD,
            },
            Ok(_) => State::Failed(Why::Broken),
            Err(why) => State::Failed(why),
        };
        let line = if matches!(client.state, State::Ready { .. }) {
            "webd: answered"
        } else {
            "webd: failed"
        };
        let mut acts = vec![Act::Log(line)];
        if let Some(next) = next {
            acts.extend(client.state.next(conn, next));
        }
        acts
    }

    pub fn next_wake(&self) -> Option<Instant> {
        self.clients
            .values()
            .filter_map(|c| c.state.deadline())
            .min()
    }

    /// An expired call gets a failure reply even if the worker has yet
    /// to return. Expire unclaimed results too.
    pub fn tick(&mut self, now: Instant) -> Vec<Act> {
        let mut acts = Vec::new();
        for (&conn, client) in &mut self.clients {
            if client.state.deadline().is_some_and(|at| now >= at) {
                let old = std::mem::replace(&mut client.state, State::Failed(Why::Silent));
                if let State::Waiting { cancel, next, .. } = old {
                    cancel.stop();
                    acts.push(Act::Break(cancel));
                    acts.push(Act::Log("webd: failed"));
                    if let Some(header) = next {
                        acts.extend(client.state.next(conn, header));
                    }
                }
            }
        }
        acts
    }
}

fn bare(conn: u64, header: Header, status: Status) -> Act {
    let mut bytes = vec![0; HEADER_LEN];
    let _ = header.reply(status).encode(&mut bytes);
    Act::Reply { conn, bytes }
}

#[cfg(test)]
mod tests;
