//! One startup channel per sealed assistant. A failed request closes
//! just its reply channel. An unreadable startup channel is retired.

use super::*;
use appd::{
    Owner,
    recipes::{self, Files},
    system::SKILL_KEYS,
};
use sumi_exchange::recipes::REQUEST_MAX;
use sumi_proto::{BAD_MESSAGE, Status, dir, file::StatReply, kind};
use sumi_rt::{file, handle_info, ns};

pub(crate) struct Channel {
    end: OwnedHandle,
    key: u64,
}

impl Channel {
    pub(crate) fn new(end: OwnedHandle, instance: Instance) -> Result<Self, Error> {
        let key = SKILL_KEYS
            .start
            .checked_add(instance.serial)
            .ok_or(Error::Invalid)?;
        if !SKILL_KEYS.contains(&key) {
            return Err(Error::Invalid);
        }
        Ok(Self { end, key })
    }

    pub(crate) fn arm(&self, port: Handle) -> Result<(), Error> {
        wait_async(
            raw(&self.end),
            SIG_READABLE | SIG_PEER_CLOSED,
            port,
            self.key,
        )
    }

    fn receive(&self, driver: &Driver, child: &ChildJob) -> Result<(), Error> {
        let mut bytes = [0; REQUEST_MAX];
        let (sender, n, reply) = read(raw(&self.end), &mut bytes)?;
        self.arm(raw(&driver.port))?;
        let Some(reply) = reply else { return Ok(()) };
        let reply = raw(&reply);
        let kind = handle_info(reply).ok().map(|info| info.kind);
        let Some(request) =
            driver
                .broker
                .skill_request(child.instance, child.system(), &sender, kind, &bytes[..n])
        else {
            return Ok(());
        };

        // The driver handles one event at a time. While it reads the file,
        // a lock or logout can arrive, or Kokoro can cancel or exit.
        let until = deadline_after(250_000_000);
        let allowed = || {
            clock_get() < until
                && driver.desktop.as_ref().is_some_and(|d| !d.locked)
                && child.owner == Owner::from(&sender)
                && child.owner.uid == driver.owner.uid
                && child.running_now()
                && matches!(
                    wait_one(raw(&self.end), SIG_PEER_CLOSED, 0),
                    Err(Error::TimedOut)
                )
                && matches!(wait_one(reply, SIG_PEER_CLOSED, 0), Err(Error::TimedOut))
                && driver.ending.as_ref().is_some_and(ending::Control::calm)
                && matches!(
                    wait_one(driver.issuer, SIG_READABLE | SIG_PEER_CLOSED, 0),
                    Err(Error::TimedOut)
                )
        };
        if allowed()
            && let (Ok(user), Ok(home)) = (std::env::var("USER"), std::env::var("HOME"))
            && let Some(data) = recipes::load(
                &View {
                    view: driver.view,
                    until,
                },
                driver.owner.uid,
                &user,
                &home,
                request,
            )
            && let Some(bytes) = data.encode()
            && allowed()
        {
            let _ = channel_write(reply, &bytes, &[]);
        }
        Ok(())
    }
}

impl Driver {
    pub(super) fn skill_event(&mut self, key: u64) {
        let i = Instance {
            session: self.generation,
            serial: key - SKILL_KEYS.start,
        };
        if let Some(child) = self.children.get(&i)
            && let Some(channel) = &child.skills
            && channel.receive(self, child).is_err()
            && let Some(child) = self.children.get_mut(&i)
        {
            child.skills = None;
        }
    }
}

struct View {
    view: Handle,
    until: u64,
}

impl Files for View {
    type Node = OwnedHandle;

    fn open(&self, path: &str, want: u32) -> Result<OwnedHandle, Status> {
        // Kura walks exact components. An intermediate link is not a
        // directory. A final link reports FILE but refuses the file read.
        let flags = if want == kind::DIR { dir::DIRECTORY } else { 0 };
        let (h, kind) = ns::open(self.view, path, flags, self.until)?;
        let node = own(h);
        if kind != want {
            return Err(BAD_MESSAGE);
        }
        Ok(node)
    }
    fn stat(&self, node: &OwnedHandle) -> Option<StatReply> {
        file::stat_full(raw(node), self.until).ok()
    }
    fn each(&self, dir: &OwnedHandle, visit: &mut dyn FnMut(&str, u32) -> bool) -> Option<()> {
        ns::each_entry(raw(dir), self.until, visit).ok()
    }
    fn read(&self, node: &OwnedHandle, bytes: &mut [u8]) -> Option<usize> {
        file::read(raw(node), 0, bytes, self.until).ok()
    }
}
