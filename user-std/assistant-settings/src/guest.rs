use crate::reader;
use std::os::sumi::handle::{AsRawHandle, FromRawHandle, OwnedHandle};
use sumi_bundle::catalogue::Origin;
use sumi_proto::{NOT_FOUND, dir, kind};
use sumi_rt::{Handle, MsgInfo, channel_create, channel_read, channel_write, clock_get, file, ns};

fn own(h: Handle) -> OwnedHandle {
    // SAFETY: only called on a fresh handle from a successful open or channel creation.
    unsafe { OwnedHandle::from_raw_handle(h.0) }
}

/// The kernel stamps a message to ourselves, as in sumi_rt::own_pid.
/// A terminal's HOME or USER alone cannot identify its user.
fn uid() -> Option<u32> {
    let (a, b) = channel_create().ok()?;
    let (a, b) = (own(a), own(b));
    let mut info = MsgInfo::default();
    channel_write(Handle(a.as_raw_handle()), b"i", &[]).ok()?;
    channel_read(Handle(b.as_raw_handle()), &mut [0], &mut [], &mut info).ok()?;
    Some(info.stamp.uid)
}

/// Use only the caller's namespace. Sumi opens walk exact components
/// without following links. An absent setting needs no catalogue scan.
pub fn configured(view: Handle, home: &str, until: u64) -> Option<String> {
    reader::choose(
        home,
        until,
        clock_get,
        |path, end| {
            let (h, k) = ns::open(view, path, 0, end).ok()?;
            let f = own(h);
            if k != kind::FILE {
                return None;
            }
            let h = Handle(f.as_raw_handle());
            reader::contents(
                uid()?,
                || file::stat_full(h, end).ok(),
                |bytes| file::read(h, 0, bytes, end).ok(),
            )
        },
        |apps, origin, path, end| {
            let (h, k) = match ns::open(view, path, dir::DIRECTORY, end) {
                Ok(pair) => pair,
                // Older homes may have no applications directory. A narrowed
                // view can hide it too, so require a real, owned parent.
                Err(NOT_FOUND) if origin == Origin::Home => {
                    let parent = own(ns::open(view, home, dir::DIRECTORY, end).ok()?.0);
                    let stat = file::stat_full(Handle(parent.as_raw_handle()), end).ok()?;
                    if !reader::real_directory(stat) || stat.uid != uid()? {
                        return None;
                    }
                    return apps.refresh(origin, []).ok();
                }
                Err(_) => return None,
            };
            let root = own(h);
            let h = Handle(root.as_raw_handle());
            if k != kind::DIR || !reader::real_directory(file::stat_full(h, end).ok()?) {
                return None;
            }
            apps.scan(origin, h, end).ok()
        },
    )
}
