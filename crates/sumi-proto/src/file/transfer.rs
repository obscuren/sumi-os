//! Unfinished multipart requests. Both file services accept a `Replace` on a file
//! connection. KuraFS also accepts a `Publish` on a directory connection.
//! Each service keeps at most [`TRANSFERS`] requests, one per connection, each
//! up to [`MAX_REQUEST`](crate::dir::publish::MAX_REQUEST) bytes.
//!
//! The service calls [`Transfers::begin`] for every ordinary request and
//! [`Transfers::discard`] on an `OPEN` or a disconnect. Both remove the
//! connection's transfer. Only [`Transfers::part`] can put it back, after it
//! accepts the next part. Any intervening request or refusal ends the transfer.
//!
//! The table has fixed size. The first [`Part`] reserves the entire receive
//! buffer. It returns `NO_SPACE` unless the heap still has [`SPARE`] bytes
//! for the reply and the service's connection table.
use alloc::vec::Vec;

use super::REPLACE;
use crate::dir::Access;
use crate::dir::publish::{Assembly, PUBLISH, Part};
use crate::{ACCESS_DENIED, BAD_MESSAGE, BUSY, Header, NO_SPACE, Status};

/// Maximum number of unfinished transfers per service.
pub const TRANSFERS: usize = 2;
/// Timeout between parts, in nanoseconds. Expired transfers are reclaimed
/// on the next part from any connection or the next message on their own.
pub const PART_WAIT_NS: u64 = 5_000_000_000;
/// Minimum free block after reserving the receive buffer (`sumi_ramfs::HEAP_PROBE`).
pub const SPARE: usize = 128 << 10;

/// The unfinished transfers of one service (module docs).
#[derive(Default)]
pub struct Transfers([Option<Pending>; TRANSFERS]);

struct Pending {
    conn: u64,
    /// When it has waited too long.
    until: u64,
    parts: Assembly,
}

/// The connection's partial request when this message arrived.
/// Dropping the turn ends the transfer.
#[must_use = "dropping it ends the connection's transfer"]
pub struct Turn {
    conn: u64,
    pending: Option<Pending>,
}

/// The request allowed on this connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// A folder can accept a `Publish`, which checks its own permissions.
    Folder,
    /// A file can accept a `Replace` if its connection permits saving.
    File { allowed: bool },
}

impl Transfers {
    /// A message came on `conn`.
    pub fn begin(&mut self, conn: u64) -> Turn {
        Turn {
            conn,
            pending: self.take(conn),
        }
    }

    fn take(&mut self, conn: u64) -> Option<Pending> {
        let mine = |p: &Option<Pending>| p.as_ref().is_some_and(|p| p.conn == conn);
        self.0.iter_mut().find(|p| mine(p))?.take()
    }

    /// `conn` closed or sent a request handled outside the ordinary dispatcher.
    pub fn discard(&mut self, conn: u64) {
        self.take(conn);
    }

    /// Accept one part at monotonic time `now`. Return the complete request
    /// on the last part, after checking the current access level and target.
    /// The caller still decodes its body.
    ///
    /// A full table returns `BUSY` on the first part. A malformed, out-of-order
    /// or late part returns `BAD_MESSAGE`, as does a handle or a wrong target.
    /// A missing permission returns `ACCESS_DENIED` and a full heap `NO_SPACE`.
    pub fn part(
        &mut self,
        turn: Turn,
        target: Target,
        access: Access,
        msg: &[u8],
        handles: usize,
        now: u64,
    ) -> Result<Option<Vec<u8>>, Status> {
        for p in &mut self.0 {
            if p.as_ref().is_some_and(|p| p.until <= now) {
                *p = None;
            }
        }
        let part = Part::decode(msg)?;
        if handles != 0 || Header::decode(msg)?.txid == 0 {
            return Err(BAD_MESSAGE);
        }
        let request = match target {
            Target::Folder => PUBLISH,
            Target::File { allowed: true } => REPLACE,
            Target::File { allowed: false } => return Err(ACCESS_DENIED),
        };
        let mut parts = match turn.pending {
            Some(p) if p.until > now => p.parts,
            // Said before the others are counted: `BUSY` to a later part would be taken for
            // the answer to the whole request.
            _ if part.offset != 0 => return Err(BAD_MESSAGE),
            _ if self.0.iter().all(Option::is_some) => return Err(BUSY),
            _ => Assembly::default(),
        };
        let first = part.offset == 0;
        let whole = parts.push(part)?;
        if first {
            Vec::<u8>::new()
                .try_reserve_exact(SPARE)
                .map_err(|_| NO_SPACE)?;
        }
        let Some(whole) = whole else {
            let place = self.0.iter_mut().find(|p| p.is_none()).ok_or(BUSY)?;
            *place = Some(Pending {
                conn: turn.conn,
                until: now.saturating_add(PART_WAIT_NS),
                parts,
            });
            return Ok(None);
        };
        let header = Header::decode(&whole)?;
        if header.ordinal != request {
            return Err(BAD_MESSAGE);
        }
        match access.refusal(header, &whole) {
            None => Ok(Some(whole)),
            Some(refused) => Err(refused),
        }
    }

    #[cfg(test)]
    fn waiting(&self) -> usize {
        self.0.iter().flatten().count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dir::publish::{CHUNK, LIMIT, MAX_REQUEST, Prior, Publish};
    use crate::file::Replace;
    use crate::header::set_txid;
    use alloc::vec;

    /// A clock that is not at 0.
    const T: u64 = 70_000_000_000;

    /// A `Replace` of `old` by `new` bytes.
    fn replace(old: usize, new: usize) -> Vec<u8> {
        let mut b = vec![0; MAX_REQUEST];
        let n = Replace {
            prior: Prior {
                service: 3,
                file: 4,
                mtime_ns: 5,
                bytes: &vec![7; old],
            },
            bytes: &vec![8; new],
        }
        .encode(&mut b)
        .unwrap();
        b.truncate(n);
        b
    }
    fn publish() -> Vec<u8> {
        let mut b = vec![0; MAX_REQUEST];
        let n = Publish {
            name: "draft.txt",
            prior: None,
            bytes: &vec![8; LIMIT],
        }
        .encode(&mut b)
        .unwrap();
        b.truncate(n);
        b
    }
    /// The messages of `whole` in parts.
    fn parts(whole: &[u8]) -> Vec<Vec<u8>> {
        let part = |(i, data)| {
            let mut b = vec![0; sumi_abi::MSG_MAX_BYTES];
            let n = Part {
                token: 1,
                offset: (i * CHUNK) as u32,
                total: whole.len() as u32,
                data,
            }
            .encode(&mut b)
            .unwrap();
            b.truncate(n);
            set_txid(&mut b, 9).unwrap();
            b
        };
        whole.chunks(CHUNK).enumerate().map(part).collect()
    }
    const FILE: Target = Target::File { allowed: true };

    /// A part of a `Replace` on `conn`, as a service passes it on.
    fn send(
        t: &mut Transfers,
        conn: u64,
        part: &[u8],
        now: u64,
    ) -> Result<Option<Vec<u8>>, Status> {
        let turn = t.begin(conn);
        t.part(turn, FILE, Access::Normal, part, 0, now)
    }

    #[test]
    fn the_largest_replacement_arrives_whole() {
        for (old, new) in [(LIMIT, LIMIT), (0, LIMIT), (LIMIT, 0)] {
            let whole = replace(old, new);
            let parts = parts(&whole);
            assert!(parts.len() > 1);
            let mut t = Transfers::default();
            for (i, part) in parts.iter().enumerate() {
                let got = send(&mut t, 1, part, T).unwrap();
                if i + 1 < parts.len() {
                    assert_eq!(got, None);
                    assert_eq!(t.waiting(), 1);
                } else {
                    assert_eq!(got.as_ref(), Some(&whole));
                }
            }
            assert_eq!(t.waiting(), 0);
        }
    }

    #[test]
    fn a_part_out_of_order_ends_the_transfer() {
        let whole = replace(LIMIT, LIMIT);
        let parts = parts(&whole);
        for wrong in [0, 2, 3] {
            let mut t = Transfers::default();
            assert_eq!(send(&mut t, 1, &parts[0], T), Ok(None));
            assert_eq!(send(&mut t, 1, &parts[wrong], T), Err(BAD_MESSAGE));
            assert_eq!(t.waiting(), 0);
            // The right one comes too late. The client starts again and gets through.
            assert_eq!(send(&mut t, 1, &parts[1], T), Err(BAD_MESSAGE));
            let mut got = None;
            for part in &parts {
                got = send(&mut t, 1, part, T).unwrap();
            }
            assert_eq!(got, Some(whole.clone()));
        }
    }

    /// `BUSY` answers a first part only. The last part of a replacement is answered `BUSY` if
    /// the file has another version, and a client must be able to rely on that.
    #[test]
    fn a_third_transfer_is_busy_and_only_at_its_first_part() {
        let whole = replace(LIMIT, LIMIT);
        let parts = parts(&whole);
        let mut t = Transfers::default();
        for conn in [1, 2] {
            assert_eq!(send(&mut t, conn, &parts[0], T), Ok(None));
        }
        assert_eq!(send(&mut t, 3, &parts[0], T), Err(BUSY));
        for part in &parts[1..] {
            assert_eq!(send(&mut t, 3, part, T), Err(BAD_MESSAGE));
        }
        // The two others are not disturbed, and the first to finish makes room.
        for (i, part) in parts.iter().enumerate().skip(1) {
            for conn in [1, 2] {
                let got = send(&mut t, conn, part, T).unwrap();
                assert_eq!(got.is_some(), i + 1 == parts.len());
            }
        }
        assert_eq!(send(&mut t, 3, &parts[0], T), Ok(None));
        assert_eq!(t.waiting(), 1);
    }

    #[test]
    fn a_transfer_left_for_five_seconds_is_dropped() {
        let parts = parts(&replace(LIMIT, LIMIT));
        let mut t = Transfers::default();
        // The wait counts from the last part, not from the first.
        let mut now = T;
        for part in &parts {
            let got = send(&mut t, 1, part, now).unwrap();
            assert_eq!(got.is_some(), part == parts.last().unwrap());
            now += PART_WAIT_NS - 1;
        }
        // Too late for its own next part, with and without other transfers beside it.
        for others in 0..=2 {
            let mut t = Transfers::default();
            assert_eq!(send(&mut t, 1, &parts[0], T), Ok(None));
            let late = T + PART_WAIT_NS;
            for conn in 0..others {
                assert_eq!(send(&mut t, 10 + conn, &parts[0], late), Ok(None));
            }
            for part in &parts[1..] {
                assert_eq!(send(&mut t, 1, part, late), Err(BAD_MESSAGE));
            }
        }
        // And its place is free for another connection, not a moment earlier.
        let mut t = Transfers::default();
        for conn in [1, 2] {
            assert_eq!(send(&mut t, conn, &parts[0], T), Ok(None));
        }
        assert_eq!(send(&mut t, 3, &parts[0], T + PART_WAIT_NS - 1), Err(BUSY));
        assert_eq!(send(&mut t, 3, &parts[0], T + PART_WAIT_NS), Ok(None));
        assert_eq!(t.waiting(), 1);
        // A clock at its end does not wrap.
        assert_eq!(send(&mut t, 4, &parts[0], u64::MAX - 1), Ok(None));
        assert_eq!(send(&mut t, 4, &parts[1], u64::MAX - 1), Ok(None));
    }

    #[test]
    fn any_other_request_and_a_close_end_the_transfer() {
        let parts = parts(&replace(LIMIT, LIMIT));
        // Another request is a turn that no part takes up, also a part that the service refused.
        let other_request = |t: &mut Transfers, conn| drop(t.begin(conn));
        for end in [other_request, Transfers::discard] {
            let mut t = Transfers::default();
            for conn in [1, 2] {
                assert_eq!(send(&mut t, conn, &parts[0], T), Ok(None));
            }
            end(&mut t, 1);
            assert_eq!(t.waiting(), 1);
            assert_eq!(send(&mut t, 1, &parts[1], T), Err(BAD_MESSAGE));
            // The other connection's goes on.
            assert_eq!(send(&mut t, 2, &parts[1], T), Ok(None));
        }
    }

    /// The level is asked about the whole request too, so one that changed after the first part
    /// counts.
    #[test]
    fn the_whole_request_is_asked_about_again() {
        use Access::*;
        let (saved, published) = (replace(LIMIT, LIMIT), publish());
        for (whole, target, level, allowed) in [
            (&saved, FILE, Normal, true),
            (&saved, FILE, Data, true),
            (&saved, FILE, Access::Replace, true),
            (&saved, FILE, ReadOnly, false),
            (&saved, FILE, ReadFile, false),
            (&published, Target::Folder, Normal, true),
            (&published, Target::Folder, Data, true),
            (&published, Target::Folder, Access::Replace, false),
            (&published, Target::Folder, ReadOnly, false),
        ] {
            let answer = if allowed {
                Ok(Some(whole.clone()))
            } else {
                Err(ACCESS_DENIED)
            };
            assert_eq!(arrive(whole, target, level), answer, "{target:?} {level:?}");
        }
    }

    /// The answer to the last part of `whole`, sent to `target` at the level `last`, after
    /// parts that were all taken.
    fn arrive(whole: &[u8], target: Target, last: Access) -> Result<Option<Vec<u8>>, Status> {
        let parts = parts(whole);
        let (end, first) = parts.split_last().unwrap();
        let mut t = Transfers::default();
        for part in first {
            let turn = t.begin(1);
            assert_eq!(t.part(turn, target, Access::Normal, part, 0, T), Ok(None));
        }
        let turn = t.begin(1);
        let answer = t.part(turn, target, last, end, 0, T);
        assert_eq!(t.waiting(), 0);
        answer
    }

    /// A file takes a `Replace` alone and a folder a `Publish` alone, however it is wrapped.
    #[test]
    fn the_whole_must_be_the_one_request_of_its_connection() {
        let with_ordinal = |ordinal| {
            let mut b = vec![0; 2 * CHUNK];
            Header::new(ordinal).encode(&mut b).unwrap();
            set_txid(&mut b, 9).unwrap();
            b
        };
        for whole in [
            vec![0xff; 2 * CHUNK],
            with_ordinal(crate::dir::CONFINE),
            with_ordinal(crate::dir::publish::STAGE),
            with_ordinal(crate::file::WRITE),
        ] {
            for target in [FILE, Target::Folder] {
                assert_eq!(arrive(&whole, target, Access::Normal), Err(BAD_MESSAGE));
            }
        }
        let (saved, published) = (replace(LIMIT, LIMIT), publish());
        assert_eq!(arrive(&published, FILE, Access::Normal), Err(BAD_MESSAGE));
        let folder = arrive(&saved, Target::Folder, Access::Normal);
        assert_eq!(folder, Err(BAD_MESSAGE));
    }

    /// A connection that was not opened to read and write is told so at the first part, and
    /// takes no place.
    #[test]
    fn a_file_that_may_not_be_written_takes_no_part() {
        let refused = Target::File { allowed: false };
        let mut t = Transfers::default();
        for part in parts(&replace(LIMIT, LIMIT)) {
            let turn = t.begin(1);
            let answer = t.part(turn, refused, Access::Normal, &part, 0, T);
            assert_eq!(answer, Err(ACCESS_DENIED));
            assert_eq!(t.waiting(), 0);
        }
    }

    #[test]
    fn a_part_with_a_handle_or_without_a_transaction_is_refused() {
        let parts = parts(&replace(LIMIT, LIMIT));
        let mut t = Transfers::default();
        assert_eq!(send(&mut t, 1, &parts[0], T), Ok(None));
        let turn = t.begin(1);
        let handle = t.part(turn, FILE, Access::Normal, &parts[1], 1, T);
        assert_eq!(handle, Err(BAD_MESSAGE));
        assert_eq!(t.waiting(), 0);
        let mut b = parts[0].clone();
        set_txid(&mut b, 0).unwrap();
        assert_eq!(send(&mut t, 1, &b, T), Err(BAD_MESSAGE));
        assert_eq!(t.waiting(), 0);
    }

    /// Whatever ten connections send, at most two transfers are held, and a whole request comes
    /// out only as it was sent.
    #[test]
    fn random_parts_never_hold_more_than_two() {
        let wholes = [replace(LIMIT, LIMIT), replace(5, LIMIT)];
        let messages: Vec<Vec<Vec<u8>>> = wholes.iter().map(|w| parts(w)).collect();
        let mut x = 0x5EED_u64;
        let mut next = |below: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % below as u64) as usize
        };
        let mut t = Transfers::default();
        // Which request each connection sends, and its next part.
        let mut at = [(0, 0); 10];
        let (mut whole, mut busy) = (0, 0);
        let mut now = T;
        for _ in 0..20_000 {
            let conn = next(at.len());
            let (kind, i) = at[conn];
            now += [0, 1_000_000, PART_WAIT_NS / 2][next(3)];
            let mut b = messages[kind][i].clone();
            match next(40) {
                0 => b.truncate(next(b.len())),
                1 => {
                    // The header and the part's own fields, not the request in it.
                    let n = next(36);
                    b[n] ^= 1 << next(8);
                }
                2 => t.discard(conn as u64),
                3 => drop(t.begin(conn as u64)),
                _ => {}
            }
            at[conn] = match send(&mut t, conn as u64, &b, now) {
                Ok(Some(got)) => {
                    assert_eq!(got, wholes[kind]);
                    whole += 1;
                    (next(wholes.len()), 0)
                }
                // A flipped total can make it wait for more than there is.
                Ok(None) => (kind, (i + 1) % messages[kind].len()),
                Err(e) => {
                    assert!(e == BAD_MESSAGE || (e == BUSY && i == 0), "{e}, part {i}");
                    busy += usize::from(e == BUSY);
                    (next(wholes.len()), 0)
                }
            };
            assert!(t.waiting() <= TRANSFERS);
        }
        assert!(whole > 50 && busy > 50, "{whole} whole, {busy} busy");
    }
}
