//! Background calls only. No path, owner or service name comes from a caller.

use super::{REPLY_MAX, Reply, Request};
use std::os::sumi::{
    handle::{AsRawHandle, FromRawHandle, IntoRawHandle, OwnedHandle},
    startup,
};
use std::sync::OnceLock;
use sumi_rt::{
    Error, Handle, MsgInfo, SIG_PEER_CLOSED, SIG_READABLE, channel_create, channel_read,
    channel_write, clock_get, deadline_after, wait_one,
};

pub fn list(stopped: impl Fn() -> bool) -> Option<Vec<String>> {
    match call(Request::List, stopped)? {
        Reply::Names(names) => Some(names),
        _ => None,
    }
}

pub fn read(name: &str, stopped: impl Fn() -> bool) -> Option<Vec<u8>> {
    match call(Request::Read(name), stopped)? {
        Reply::File(bytes) => Some(bytes),
        _ => None,
    }
}

fn call(request: Request<'_>, stopped: impl Fn() -> bool) -> Option<Reply> {
    static BROKER: OnceLock<Option<OwnedHandle>> = OnceLock::new();
    let until = deadline_after(1_000_000_000);
    let broker = BROKER.get_or_init(|| startup::take("skills")).as_ref()?;
    let message = request.encode()?;
    let (a, b) = channel_create().ok()?;
    // SAFETY: both handles are fresh. Only a successful write moves b.
    let (_local, remote) = unsafe {
        (
            OwnedHandle::from_raw_handle(a.0),
            OwnedHandle::from_raw_handle(b.0),
        )
    };
    let expired = || stopped() || clock_get() >= until;
    if expired() {
        return None;
    }
    channel_write(Handle(broker.as_raw_handle()), &message, &[b]).ok()?;
    let _ = remote.into_raw_handle();
    loop {
        if expired() {
            return None;
        }
        let next = until.min(deadline_after(16_000_000));
        match wait_one(a, SIG_READABLE | SIG_PEER_CLOSED, next) {
            Err(Error::TimedOut) => continue,
            Err(_) => return None,
            Ok(_) => break,
        }
    }
    let mut bytes = vec![0; REPLY_MAX];
    let mut info = MsgInfo::default();
    channel_read(a, &mut bytes, &mut [], &mut info).ok()?;
    if expired() {
        return None;
    }
    Reply::decode(&bytes[..info.bytes as usize])
}
