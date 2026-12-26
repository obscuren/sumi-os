//! The Sumi port loop. The workers and the helper do all operations
//! that can wait for the network.

use std::collections::VecDeque;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use sumi_net::{Net, Sys};
use sumi_proto::web::Why;
use sumi_proto::{NOT_FOUND, Status, UNSUPPORTED, dir, kind};
use sumi_rt::serve::{Handler, OpenRequest, Reply, Server};
use sumi_rt::{
    Error, Handle, MsgInfo, PACKET_USER, Packet, WAIT_FOREVER, bootstrap, deadline_after,
    debug_write, handle_close, lifecycle, ns, port_create, port_queue, port_wait,
};
use webd::House;
use webd::questions::{Act, Questions};
use webd::worker::{self, Answer, Cancel, Work};

const KEY_LIFECYCLE: u64 = 1;
const KEY_WORKER: u64 = 2;
// As for llmd, with space for TLS and certificate checks.
const WORKER_STACK: usize = 1 << 20;
const HELPER_STACK: usize = 128 << 10;

/// Ask netd once per call. If its view of the local network cannot
/// be obtained, the worker may not connect anywhere.
fn house() -> Result<House, Why> {
    let deadline = deadline_after(5_000_000_000);
    let view = ns::root().ok_or(Why::Offline)?;
    let net = Net::open(Sys, view, deadline);
    let _ = handle_close(view);
    let status = net
        .map_err(|_| Why::Offline)?
        .status(deadline)
        .map_err(|_| Why::Offline)?;
    let networks: Vec<_> = status
        .interfaces
        .iter()
        .filter_map(|interface| interface.addr)
        .map(|(address, prefix)| (address.into(), prefix))
        .collect();
    Ok(House::of(&networks))
}

type Ended = (u64, Answer);

struct Webd {
    log: Handle,
    port: Handle,
    questions: Questions,
    acts: VecDeque<Act>,
    ended: (Sender<Ended>, Receiver<Ended>),
    breaks: Sender<Arc<Cancel>>,
}

impl Handler for Webd {
    fn open(&mut self, open: &OpenRequest<'_>) -> Result<u32, Status> {
        match (open.from, open.path, open.flags & dir::NODE != 0) {
            (None, "", false) => {}
            (None, _, _) => return Err(NOT_FOUND),
            (Some(_), _, _) => return Err(UNSUPPORTED),
        }
        let uid = open.on_behalf_of.map_or(0, |stamp| stamp.uid);
        self.questions.open(open.conn, uid)?;
        Ok(kind::SERVICE)
    }

    fn request(&mut self, conn: u64, msg: &[u8], _: &MsgInfo, handles: &[Handle]) -> Option<Reply> {
        for &handle in handles {
            let _ = handle_close(handle);
        }
        self.acts.extend(
            self.questions
                .request(conn, msg, !handles.is_empty(), Instant::now()),
        );
        None
    }

    fn closed(&mut self, conn: u64) {
        self.acts.extend(self.questions.closed(conn));
    }
}

impl Webd {
    fn start(&mut self, work: Work) {
        let conn = work.conn;
        let (port, ended) = (self.port, self.ended.0.clone());
        let job = move || {
            let answer = worker::run(work, house());
            if ended.send((conn, answer)).is_err() {
                return;
            }
            // Only a wake-up. Every turn checks the channel, so a full
            // port is harmless. A worker also sets a deadline in the loop.
            let packet = Packet {
                key: KEY_WORKER,
                kind: PACKET_USER,
                reserved: 0,
                data: [0; 4],
            };
            let _ = port_queue(port, &packet);
        };
        if thread::Builder::new()
            .stack_size(WORKER_STACK)
            .spawn(job)
            .is_err()
        {
            let _ = debug_write(self.log, "webd: no worker");
            self.acts
                .extend(self.questions.ended(conn, Err(Why::Broken), Instant::now()));
        }
    }

    fn run(&mut self, server: &mut Server) {
        while let Some(act) = self.acts.pop_front() {
            match act {
                Act::Reply { conn, bytes } => {
                    server.send_reply(
                        conn,
                        Reply {
                            bytes,
                            handles: Vec::new(),
                        },
                        self,
                    );
                }
                Act::Start(work) => {
                    // A client may have gone during delivery of the
                    // acknowledgement, before the next port packet.
                    if server.peer_open(work.conn) {
                        self.start(work);
                    } else {
                        server.close(work.conn, self);
                        self.acts.extend(self.questions.ended(
                            work.conn,
                            Err(Why::Broken),
                            Instant::now(),
                        ));
                    }
                }
                Act::Break(cancel) => {
                    let _ = self.breaks.send(cancel);
                }
                Act::Log(line) => {
                    let _ = debug_write(self.log, line);
                }
            }
        }
    }

    fn serve(&mut self, server: &mut Server, own: Option<Handle>) -> Result<(), Error> {
        loop {
            while let Ok((conn, answer)) = self.ended.1.try_recv() {
                self.acts
                    .extend(self.questions.ended(conn, answer, Instant::now()));
            }
            self.acts.extend(self.questions.tick(Instant::now()));
            self.run(server);
            let deadline = self.questions.next_wake().map_or(WAIT_FOREVER, |at| {
                let left: Duration = at.saturating_duration_since(Instant::now());
                deadline_after(u64::try_from(left.as_nanos()).unwrap_or(u64::MAX))
            });
            let packet = match port_wait(self.port, deadline) {
                Err(Error::TimedOut) => continue,
                other => other?,
            };
            if server.owns(packet.key) {
                server.dispatch(&packet, self);
                self.run(server);
            } else if packet.key == KEY_LIFECYCLE
                && let Some(own) = own
                && lifecycle::on_packet(own, self.port, KEY_LIFECYCLE).is_some()
            {
                // Process exit releases every socket and worker.
                return Ok(());
            }
        }
    }
}

pub fn main() -> ExitCode {
    let mut boot = bootstrap();
    let Some(log) = boot.take("debug_log") else {
        return ExitCode::from(1);
    };
    let Some(outgoing) = boot.take("outgoing") else {
        let _ = debug_write(log, "webd: a bootstrap handle is missing");
        return ExitCode::from(1);
    };
    let Ok(port) = port_create() else {
        let _ = debug_write(log, "webd: no port");
        return ExitCode::from(3);
    };
    let own = lifecycle::take();
    if let Some(own) = own
        && lifecycle::watch(own, port, KEY_LIFECYCLE).is_err()
    {
        let _ = debug_write(log, "webd: cannot watch lifecycle");
    }
    let (breaks, cancelled) = channel::<Arc<Cancel>>();
    let helper = thread::Builder::new()
        .stack_size(HELPER_STACK)
        .spawn(move || {
            for cancel in cancelled {
                cancel.interrupt();
            }
        });
    if helper.is_err() {
        let _ = debug_write(log, "webd: no helper");
        return ExitCode::from(3);
    }
    let mut web = Webd {
        log,
        port,
        questions: Questions::default(),
        acts: VecDeque::new(),
        ended: channel(),
        breaks,
    };
    let Ok(mut server) = Server::new(port, outgoing) else {
        let _ = debug_write(log, "webd: cannot serve /svc/web");
        return ExitCode::from(3);
    };
    server.set_log(log);
    #[cfg(feature = "guest-check")]
    let _ = debug_write(log, "webd: loopback check only");
    let _ = debug_write(log, "webd: serving /svc/web");
    match web.serve(&mut server, own) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => {
            let _ = debug_write(log, "webd: port failed");
            ExitCode::from(4)
        }
    }
}
