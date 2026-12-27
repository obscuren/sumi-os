//! Read the sealed system recipes once, before the first question. A missing,
//! incomplete or late catalogue leaves Kokoro with no system skills for this run.

use std::sync::mpsc;
use std::time::Duration;
use sumi_ai::Skills;
use sumi_proto::kind;

#[cfg(target_os = "sumi")]
pub fn load() -> Skills {
    use sumi_rt::{Handle, clock_get, deadline_after, file, handle_close, ns};

    struct Connection(Handle);
    impl Drop for Connection {
        fn drop(&mut self) {
            let _ = handle_close(self.0);
        }
    }

    let until = deadline_after(1_000_000_000);
    before(until, clock_get, move || {
        let root = Connection(ns::root()?);
        if clock_get() >= until {
            return None;
        }
        let (handle, node) = ns::open(
            root.0,
            "/sys/share/skills",
            sumi_proto::dir::DIRECTORY,
            until,
        )
        .ok()?;
        let folder = Connection(handle);
        if node != kind::DIR {
            return None;
        }
        catalogue(
            |each| ns::each_entry(folder.0, until, each).ok(),
            |name| {
                if clock_get() >= until {
                    return None;
                }
                let path = format!("{name}/SKILL.md");
                let (handle, node) = ns::open(folder.0, &path, 0, until).ok()?;
                let recipe = Connection(handle);
                if node != kind::FILE {
                    return None;
                }
                file::read_all(recipe.0, Skills::FILE_MAX, until).ok()
            },
        )
    })
}

// Under std even obtaining the root connection can wait indefinitely. Never
// join that thread on the window thread. A late reply goes to a closed channel.
fn before(
    until: u64,
    now: impl Fn() -> u64,
    load: impl FnOnce() -> Option<Skills> + Send + 'static,
) -> Skills {
    let (send, receive) = mpsc::channel();
    let start = std::thread::Builder::new().spawn(move || {
        let _ = send.send(load());
    });
    if start.is_err() {
        return Skills::default();
    }
    let left = Duration::from_nanos(until.saturating_sub(now()));
    match receive.recv_timeout(left) {
        Ok(Some(skills)) if now() < until => skills,
        _ => Skills::default(),
    }
}

fn catalogue(
    list: impl FnOnce(&mut dyn FnMut(&str, u32) -> bool) -> Option<()>,
    mut read: impl FnMut(&str) -> Option<Vec<u8>>,
) -> Option<Skills> {
    let mut names = Vec::new();
    // each_entry returns success even if we stop the listing ourselves.
    let mut complete = true;
    list(&mut |name, node| {
        if node != kind::DIR || names.len() == Skills::MAX || !Skills::valid_name(name) {
            complete = false;
            return false;
        }
        names.push(name.to_owned());
        true
    })?;
    if !complete {
        return None;
    }
    let mut files = Vec::new();
    for name in names {
        let bytes = read(&name)?;
        files.push((name, bytes));
    }
    Skills::system(files)
}

#[cfg(test)]
mod tests;
