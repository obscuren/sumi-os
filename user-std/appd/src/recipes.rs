//! The broker reads a personal recipe from its own view. Neither paths
//! nor identities are part of the assistant's request.

use crate::{Owner, Session, Stamp, system::SystemApp};
use std::collections::BTreeSet;
use sumi_exchange::recipes::{FILE_MAX, MAX, Reply, Request, valid_name};
use sumi_proto::{NOT_FOUND, Status, app::Instance, file::StatReply, kind};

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
        Request::decode(bytes)
    }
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
        Request::Read(_) => return None,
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
        Request::List => {
            let mut names = BTreeSet::new();
            // each_entry returns success even when the callback stopped it.
            let mut complete = true;
            files.each(&node, &mut |name, kind| {
                complete = names.len() < MAX
                    && kind == kind::DIR
                    && valid_name(name)
                    && names.insert(name.to_owned());
                complete
            })?;
            if !complete {
                return None;
            }
            Reply::Names(names.into_iter().collect())
        }
        Request::Read(_) => {
            if before.size > FILE_MAX as u64 {
                return None;
            }
            // One read, with room for an extra byte in case the file grew.
            let size = before.size as usize;
            let mut bytes = vec![0; size + 1];
            if files.read(&node, &mut bytes)? != size {
                return None;
            }
            bytes.truncate(size);
            Reply::File(bytes)
        }
    };
    // A rename can leave the original handle valid. Check the name again.
    let current = files.open(&path, want).ok()?;
    (files.stat(&current)? == before).then_some(reply)
}

#[cfg(test)]
mod tests;
