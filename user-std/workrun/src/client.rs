//! Kokoro's end of the launch channel. Only the background thread sends.
//! Closing this call's private endpoint also stops a command with no output.

use std::os::sumi::{handle::OwnedHandle, startup};
use std::sync::OnceLock;
use sumi_rt::{Error, SIG_PEER_CLOSED, SIG_READABLE, channel_create, deadline_after, wait_one};

use crate::channel::{object, own, raw, read, receive, send};
use crate::wire::{Job, START, Said};

fn launcher() -> Option<&'static OwnedHandle> {
    static LAUNCHER: OnceLock<Option<OwnedHandle>> = OnceLock::new();
    LAUNCHER.get_or_init(|| startup::take("commands")).as_ref()
}

pub fn available() -> bool {
    launcher().is_some_and(|h| matches!(wait_one(raw(h), SIG_PEER_CLOSED, 0), Err(Error::TimedOut)))
}

/// Waits at most one screen refresh between checks of the cancellation flag.
pub fn execute(
    line: String,
    rows: &[u8],
    stopped: impl Fn() -> bool,
) -> Result<(Said, Vec<u8>), Error> {
    let launcher = launcher().ok_or(Error::PeerClosed)?;
    let job = Job {
        line,
        bytes: rows.len() as u64,
    }
    .encode()
    .ok_or(Error::Invalid)?;
    let data = object(rows)?;
    let (a, b) = channel_create()?;
    let (ours, theirs) = (own(a), own(b));
    if stopped() {
        return Err(Error::PeerClosed);
    }
    send(launcher, &START, theirs)?;
    send(&ours, &job, data)?;
    let wait = |signals| loop {
        if stopped() {
            return Err(Error::PeerClosed);
        }
        match wait_one(raw(&ours), signals, deadline_after(16_000_000)) {
            Err(Error::TimedOut) => continue,
            result => return result,
        }
    };
    wait(SIG_READABLE | SIG_PEER_CLOSED)?;
    let (msg, handle) = receive(&ours)?;
    let said = Said::decode(&msg, usize::from(handle.is_some())).ok_or(Error::Invalid)?;
    let data = match said {
        Said::Out { bytes, .. } => read(handle.ok_or(Error::Invalid)?, bytes)?,
        _ => Vec::new(),
    };
    wait(SIG_PEER_CLOSED)?;
    Ok((said, data))
}
