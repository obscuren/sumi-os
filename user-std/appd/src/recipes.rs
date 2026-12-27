//! The assistant chooses a recipe by name and, for an app, a window.
//! Only the broker chooses the installation and the file to open.

use crate::{Owner, Session, Stamp, system::SystemApp};
use std::collections::BTreeSet;
use sumi_exchange::recipes::{FILE_MAX, MAX, Reply, Request, valid_name};
use sumi_proto::{NOT_FOUND, Status, app::Instance, file::StatReply, kind, window::listing::Row};

mod bundle;
pub use bundle::Bundle;

/// From the child job, installation and live description channel.
#[derive(Clone, Copy)]
pub struct Target {
    pub instance: Instance,
    pub owner: Owner,
    pub installation: [u8; 32],
    pub describes: bool,
}

impl<T> Session<T> {
    /// Use the sealed identity of the child that owns the channel and
    /// the kernel stamp of this particular message, even after Ready.
    pub fn skill_request<'a>(
        &self,
        instance: Instance,
        app: Option<&SystemApp>,
        sender: &Stamp,
        reply_kind: Option<u32>,
        bytes: &'a [u8],
    ) -> Option<Request<'a>> {
        let running = self.live.get(&instance)?;
        if !app?.rights.skills
            || self.check_launch().is_err()
            || running.handlers.is_none()
            || running.owner != Some(Owner::from(sender))
            || sender.uid != self.user
            || reply_kind != Some(sumi_abi::HANDLE_KIND_CHANNEL)
        {
            return None;
        }
        let request = Request::decode(bytes)?;
        if request.target().is_some() {
            crate::reads::allowed(app, false).ok()?;
        }
        Some(request)
    }

    /// The lease supplies the generation. The authenticated listing supplies
    /// both the reader's focus and the target's current desktop and state.
    pub fn recipe_target(
        &self,
        target: Target,
        pair: (u64, u64),
        leases: impl IntoIterator<Item = (u64, u64)>,
        rows: Result<Vec<Row>, Status>,
    ) -> bool {
        self.check_launch().is_ok()
            && target.instance.session == self.generation
            && target.owner.uid == self.user
            && target.describes
            && self.live.get(&target.instance).is_some_and(|r| {
                r.handlers.is_some()
                    && r.owner == Some(target.owner)
                    && r.profile.installation == target.installation
            })
            && leases.into_iter().any(|lease| lease == pair)
            && rows.is_ok_and(|rows| {
                rows.iter()
                    .any(|r| r.launch == pair.1 && r.here && !r.minimized)
            })
    }
}

/// Sampled again after every call that can wait, including the final
/// window listing. Lock and logout arrive on separate control channels.
#[derive(Clone, Copy)]
pub struct Controls {
    pub issuer_clear: bool,
    pub ending_clear: bool,
    pub reply_live: bool,
    pub reader_live: bool,
}

impl Controls {
    fn ready(self) -> bool {
        self.reader_live && self.reply_live && self.ending_clear && self.issuer_clear
    }
}

pub fn checked_reply(
    controls: impl Fn() -> Controls,
    eligible: impl Fn() -> bool,
    read: impl FnOnce() -> Option<Reply>,
) -> Option<Vec<u8>> {
    let allowed = || controls().ready() && eligible() && controls().ready();
    if !allowed() {
        return None;
    }
    let bytes = read()?.encode()?;
    allowed().then_some(bytes)
}

/// All operations share a deadline. An open must match the requested kind
/// and must not follow links. The callback stops the directory walk on false.
pub trait Files {
    type Node;
    fn open(&self, path: &str, want: u32) -> Result<Self::Node, Status>;
    fn stat(&self, node: &Self::Node) -> Option<StatReply>;
    fn each(&self, dir: &Self::Node, visit: &mut dyn FnMut(&str, u32) -> bool) -> Option<()>;
    fn read(&self, file: &Self::Node, bytes: &mut [u8]) -> Option<usize>;
}

fn owned(stat: StatReply, uid: u32, kind: u32) -> bool {
    stat.uid == uid && stat.kind == kind && stat.service_id != 0 && stat.file_id != 0
}

fn names<F: Files>(files: &F, dir: &F::Node) -> Option<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    // each_entry returns success even when the callback stopped it.
    let mut complete = true;
    files.each(dir, &mut |name, kind| {
        complete = names.len() < MAX
            && kind == kind::DIR
            && valid_name(name)
            && names.insert(name.to_owned());
        complete
    })?;
    complete.then_some(names)
}

fn contents<F: Files>(files: &F, file: &F::Node, size: u64) -> Option<Vec<u8>> {
    if size > FILE_MAX as u64 {
        return None;
    }
    // One read, with room for an extra byte in case the file grew.
    let size = size as usize;
    let mut bytes = vec![0; size + 1];
    if files.read(file, &mut bytes)? != size {
        return None;
    }
    bytes.truncate(size);
    Some(bytes)
}

/// USER and HOME are supplied to appd by logind. Check the home itself
/// before treating a missing configuration folder as an empty list.
pub fn load(
    files: &impl Files,
    uid: u32,
    user: &str,
    home: &str,
    request: Request<'_>,
) -> Option<Reply> {
    if home.strip_prefix("/home/") != Some(user)
        || user.len() > sumi_proto::homes::NAME_MAX
        || user.contains('/')
        || !sumi_bundle::relative_path(user)
    {
        return None;
    }
    let root = format!("{home}/.config/sumi/skills");
    let (path, want) = match request {
        Request::List => (root, kind::DIR),
        Request::Read(name) if valid_name(name) => (format!("{root}/{name}/SKILL.md"), kind::FILE),
        _ => return None,
    };
    let parent = files.stat(&files.open(home, kind::DIR).ok()?)?;
    if !owned(parent, uid, kind::DIR) {
        return None;
    }
    let node = match files.open(&path, want) {
        Ok(node) => node,
        Err(NOT_FOUND) if request == Request::List => return Some(Reply::Names(Vec::new())),
        Err(_) => return None,
    };
    let before = files.stat(&node)?;
    if !owned(before, uid, want) || before.service_id != parent.service_id {
        return None;
    }

    let reply = match request {
        Request::List => Reply::Names(names(files, &node)?.into_iter().collect()),
        Request::Read(_) => Reply::File(contents(files, &node, before.size)?),
        Request::AppList(..) | Request::AppRead(..) => return None,
    };
    // A rename can leave the original handle valid. Check the name again.
    let current = files.open(&path, want).ok()?;
    (files.stat(&current)? == before).then_some(reply)
}

#[cfg(test)]
mod tests;
