//! One startup channel per sealed assistant. A failed request closes
//! just its reply channel. An unreadable startup channel is retired.

use super::*;
use appd::{
    Owner,
    policy::Subject,
    recipes::{self, Bundle, Controls, Files, Target},
    system::SKILL_KEYS,
};
use sumi_bundle::catalogue::Entry;
use sumi_exchange::recipes::REQUEST_MAX;
use sumi_proto::{BAD_MESSAGE, Status, dir, file::StatReply, kind};
use sumi_rt::{file, handle_info, ns};

const BUDGET_NS: u64 = 250_000_000;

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
        let until = deadline_after(BUDGET_NS);
        let controls = || Controls {
            reader_live: clock_get() < until
                && driver.desktop.as_ref().is_some_and(|d| !d.locked)
                && child.owner == Owner::from(&sender)
                && child.owner.uid == driver.owner.uid
                && child.running_now()
                && matches!(
                    wait_one(raw(&self.end), SIG_PEER_CLOSED, 0),
                    Err(Error::TimedOut)
                ),
            reply_live: matches!(wait_one(reply, SIG_PEER_CLOSED, 0), Err(Error::TimedOut)),
            ending_clear: driver.ending.as_ref().is_some_and(ending::Control::calm),
            issuer_clear: matches!(
                wait_one(driver.issuer, SIG_READABLE | SIG_PEER_CLOSED, 0),
                Err(Error::TimedOut)
            ),
        };
        // The driver cannot replace an instance during this event. Both
        // windowd and the process can still withdraw the window.
        let target = if let Some(pair) = request.target() {
            let mut owners = driver
                .children
                .values()
                .filter(|c| c.surfaces().any(|(_, window)| window == pair.1));
            let Some(owner) = owners.next() else {
                return Ok(());
            };
            if owners.next().is_some() || owner.instance == child.instance {
                return Ok(());
            }
            Some((owner, pair))
        } else {
            None
        };
        let eligible = || {
            target.is_none_or(|(owner, pair)| {
                driver.recipe_window(child, owner, pair, until).is_some()
            })
        };
        let load = || {
            if let Some((owner, _)) = target {
                let at = &driver.access.entries.get(&owner.instance)?.location;
                let root = driver.applications(at.origin, until).ok()??;
                return owner.recipes.as_ref()?.load(
                    &View {
                        view: raw(&root),
                        until,
                    },
                    at,
                    request,
                );
            }
            let user = std::env::var("USER").ok()?;
            let home = std::env::var("HOME").ok()?;
            recipes::load(
                &View {
                    view: driver.view,
                    until,
                },
                driver.owner.uid,
                &user,
                &home,
                request,
            )
        };
        if let Some(bytes) = recipes::checked_reply(controls, eligible, load) {
            let _ = channel_write(reply, &bytes, &[]);
        }
        Ok(())
    }
}

impl Driver {
    pub(super) fn pin_recipes(
        &self,
        root: Handle,
        entry: &Entry,
        who: &Subject,
        until: u64,
    ) -> Option<Bundle> {
        let until = until.min(deadline_after(BUDGET_NS));
        let files = View { view: root, until };
        let bundle = Bundle::pin(&files, who.user, &entry.location, || {
            self.pin_code(entry, until)
                .is_ok_and(|set| set.digest() == who.code && set.source() == entry.source)
        })?;
        (clock_get() < until).then_some(bundle)
    }

    fn recipe_window(
        &self,
        reader: &ChildJob,
        owner: &ChildJob,
        pair: (u64, u64),
        until: u64,
    ) -> Option<()> {
        owner.recipes.as_ref()?;
        let instance = owner.instance;
        let (who, _) = self.access.live.get(&instance)?;
        let entry = self.access.entries.get(&instance)?;
        let record = self.registry.get(&entry.location)?;
        if who.user != self.owner.uid
            || record.installation != who.installation
            || record.code != who.code
            || record.manifest != entry.source
        {
            return None;
        }
        let target = Target {
            instance,
            owner: owner.owner,
            installation: who.installation,
            describes: self.desktop.as_ref()?.clients.can_describe(owner),
        };
        // The lease checks windowd's stamp. A list is only available to
        // the active reader and does not ask any application to answer.
        (self
            .broker
            .recipe_target(target, pair, owner.surfaces(), reader.windows(until))
            && owner.running_now())
        .then_some(())
    }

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
