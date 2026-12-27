//! A private start channel to the sealed assistant. Each job lasts at most
//! until its runner exits or the assistant goes away.

use super::*;
use appd::Owner;
use appd::system::{COMMAND_LIMITS, COMMAND_VIEW, SystemApp};
use std::os::sumi::process::{ChildExt, CommandExt};
use std::process::{Child, Command, Stdio};
use sumi_abi::{JOB_NEW_APP, SIG_EXITED, rights};
use sumi_rt::{handle_duplicate, handle_info, job_create, ns, quota_create};
use workrun::wire::START;

// Desktop clients reserve the last block of 2^32 keys below ending::KEY
// (clients::attach_client). Use its lower half, two keys per instance.
const BASE: u64 = (1 << 63) - (1 << 32);
pub(super) const KEYS: std::ops::Range<u64> = BASE..BASE + (1 << 31);

pub(crate) struct Channel {
    end: OwnedHandle,
    key: u64,
    running: Option<(Job, Child)>,
}

impl Channel {
    pub(crate) fn new(end: OwnedHandle, instance: Instance) -> Result<Self, Error> {
        if instance.serial >= 1 << 30 {
            return Err(Error::Invalid);
        }
        Ok(Self {
            end,
            key: BASE + instance.serial * 2,
            running: None,
        })
    }

    pub(crate) fn arm(&self, port: Handle) -> Result<(), Error> {
        wait_async(
            raw(&self.end),
            SIG_READABLE | SIG_PEER_CLOSED,
            port,
            self.key,
        )
    }

    fn offer(
        &mut self,
        driver: &Driver,
        app: &SystemApp,
        owner: Owner,
        ready: bool,
    ) -> Result<(), Error> {
        let channel = raw(&self.end);
        if !matches!(wait_one(channel, SIG_PEER_CLOSED, 0), Err(Error::TimedOut)) {
            return Err(Error::PeerClosed);
        }
        let mut bytes = [0; START.len()];
        let (sender, size, work) = read(channel, &mut bytes)?;
        let port = raw(&driver.port);
        self.arm(port)?;
        let kind = work
            .as_ref()
            .and_then(|h| handle_info(raw(h)).ok())
            .map(|i| i.kind);
        // Kokoro waits for the reply channel to close. Give the previous
        // runner one timer tick to finish exiting after it closed the channel.
        // Closing the old process handle also cancels its queued packet.
        if let Some((_, child)) = &self.running
            && wait_one(
                Handle(child.process()),
                SIG_EXITED,
                deadline_after(4_000_000),
            )
            .is_ok()
        {
            self.running = None;
        }
        if ready
            && owner.uid == driver.owner.uid
            && driver.broker.check_launch().is_ok()
            && app.permits_command(
                owner,
                Owner::from(&sender),
                &bytes[..size],
                kind,
                self.running.is_some(),
            )
            && let Some(work) = work
            && matches!(
                wait_one(raw(&work), SIG_PEER_CLOSED, 0),
                Err(Error::TimedOut)
            )
        {
            // A failed launch closes only this call. No reply goes over the start channel.
            self.running = launch(driver.parent, driver.view, port, self.key + 1, work).ok();
        }
        Ok(())
    }
}

impl Driver {
    pub(super) fn command_event(&mut self, key: u64) {
        let i = Instance {
            session: self.generation,
            serial: (key - BASE) >> 1,
        };
        let Some(child) = self.children.get_mut(&i) else {
            return;
        };
        let Some(app) = child.system() else { return };
        let owner = child.owner;
        let Some(mut channel) = child.commands.take() else {
            return;
        };
        if key == channel.key + 1 {
            // Dropping the job also ends any commands the runner left behind.
            channel.running = None;
        } else {
            let ready = self.broker.running().any(|(id, _, ready)| id == i && ready);
            if channel.offer(self, app, owner, ready).is_err() {
                return;
            }
        }
        if let Some(child) = self.children.get_mut(&i) {
            child.commands = Some(channel);
        }
    }
}

fn launch(
    parent: Handle,
    view: Handle,
    port: Handle,
    key: u64,
    work: OwnedHandle,
) -> Result<(Job, Child), Error> {
    let job = Job(own(job_create(parent, &COMMAND_LIMITS, JOB_NEW_APP)?));
    let j = raw(&job.0);
    let ns = ns::derive(
        view,
        COMMAND_VIEW,
        &[],
        quota_create(64)?,
        deadline_after(STARTUP),
    )
    .map_err(|_| Error::AccessDenied)?;
    let child = Command::new("/boot/bin/workrun")
        .env_clear()
        .current_dir("/")
        .session(None)
        .terminal(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .handle("ns", own(ns))
        .handle("work", work)
        .handle(
            "work-job",
            own(handle_duplicate(j, rights::SPAWN | rights::TRANSFER)?),
        )
        .job(own(handle_duplicate(j, rights::SPAWN)?))
        .spawn()
        .map_err(|_| Error::Invalid)?;
    wait_async(Handle(child.process()), SIG_EXITED, port, key)?;
    Ok((job, child))
}
