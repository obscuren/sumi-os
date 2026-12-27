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

fn broker() -> Option<&'static OwnedHandle> {
    static BROKER: OnceLock<Option<OwnedHandle>> = OnceLock::new();
    BROKER.get_or_init(|| startup::take("skills")).as_ref()
}

/// Whether startup included the private channel. Sends no request.
pub fn available() -> bool {
    broker().is_some()
}

pub fn list(stopped: impl Fn() -> bool) -> Option<Vec<String>> {
    names(Request::List, stopped)
}

pub fn app_list(generation: u64, window: u64, stopped: impl Fn() -> bool) -> Option<Vec<String>> {
    names(Request::AppList(generation, window), stopped)
}

fn names(request: Request<'_>, stopped: impl Fn() -> bool) -> Option<Vec<String>> {
    match call(request, stopped)? {
        Reply::Names(names) => Some(names),
        _ => None,
    }
}

pub fn read(name: &str, stopped: impl Fn() -> bool) -> Option<Vec<u8>> {
    file(Request::Read(name), stopped)
}

pub fn app_read(
    generation: u64,
    window: u64,
    name: &str,
    stopped: impl Fn() -> bool,
) -> Option<Vec<u8>> {
    file(Request::AppRead(generation, window, name), stopped)
}

fn file(request: Request<'_>, stopped: impl Fn() -> bool) -> Option<Vec<u8>> {
    match call(request, stopped)? {
        Reply::File(bytes) => Some(bytes),
        _ => None,
    }
}

fn call(request: Request<'_>, stopped: impl Fn() -> bool) -> Option<Reply> {
    let until = deadline_after(1_000_000_000);
    let broker = broker()?;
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
