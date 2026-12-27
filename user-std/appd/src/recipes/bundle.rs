//! A running copy can only supply recipes that were present when it
//! started. Retain at most MAX names, node identities and digests, no
//! file contents or open handles. All opens are relative to the broker's
//! authenticated applications directory for this installation.

use super::*;
use std::collections::BTreeMap;
use sumi_bundle::catalogue::{Location, Origin};

pub struct Bundle {
    at: Location,
    directory: StatReply,
    skills: StatReply,
    entries: BTreeMap<String, Recipe>,
}

#[derive(PartialEq, Eq)]
struct Recipe {
    folder: StatReply,
    file: StatReply,
    digest: blake3::Hash,
}

fn stat(files: &impl Files, path: &str, kind: u32) -> Option<StatReply> {
    files.stat(&files.open(path, kind).ok()?)
}

impl Bundle {
    /// Optional. A missing skills folder costs one open. Recheck the
    /// installed manifest and code only for a nonempty catalogue.
    pub fn pin(
        files: &impl Files,
        uid: u32,
        at: &Location,
        verified: impl FnOnce() -> bool,
    ) -> Option<Self> {
        let at = Location::new(at.origin, &at.directory).ok()?;
        let root = format!("{}/skills", at.directory);
        let node = files.open(&root, kind::DIR).ok()?;
        let skills = files.stat(&node)?;
        let uid = match at.origin {
            Origin::Home => uid,
            Origin::System => 0,
        };
        let directory = stat(files, &at.directory, kind::DIR)?;
        if !owned(skills, uid, kind::DIR)
            || !owned(directory, uid, kind::DIR)
            || skills.service_id != directory.service_id
        {
            return None;
        }
        let names = names(files, &node)?;
        if names.is_empty() || !verified() {
            return None;
        }
        let mut bundle = Self {
            at,
            directory,
            skills,
            entries: BTreeMap::new(),
        };
        for name in names {
            let (recipe, _) = bundle.recipe(files, &name)?;
            bundle.entries.insert(name, recipe);
        }
        bundle.unchanged(files)?;
        Some(bundle)
    }

    fn unchanged(&self, files: &impl Files) -> Option<()> {
        let dir = &self.at.directory;
        (stat(files, &format!("{dir}/skills"), kind::DIR)? == self.skills
            && stat(files, dir, kind::DIR)? == self.directory)
            .then_some(())
    }

    fn recipe(&self, files: &impl Files, name: &str) -> Option<(Recipe, Vec<u8>)> {
        // The name is from names() at launch or a key in that same set.
        let folder_path = format!("{}/skills/{name}", self.at.directory);
        let path = format!("{folder_path}/SKILL.md");
        let folder = stat(files, &folder_path, kind::DIR)?;
        if !owned(folder, self.skills.uid, kind::DIR) || folder.service_id != self.skills.service_id
        {
            return None;
        }
        let node = files.open(&path, kind::FILE).ok()?;
        let file = files.stat(&node)?;
        if !owned(file, folder.uid, kind::FILE) || file.service_id != folder.service_id {
            return None;
        }
        let bytes = contents(files, &node, file.size)?;
        if bytes.is_empty()
            || bytes.contains(&0)
            || str::from_utf8(&bytes).is_err()
            || stat(files, &path, kind::FILE)? != file
            || stat(files, &folder_path, kind::DIR)? != folder
        {
            return None;
        }
        let digest = blake3::hash(&bytes);
        Some((
            Recipe {
                folder,
                file,
                digest,
            },
            bytes,
        ))
    }

    /// A listing checks every file. A read checks only the requested
    /// launch entry. Edited or replaced entries cannot supply fresh text.
    pub fn load(&self, files: &impl Files, at: &Location, request: Request<'_>) -> Option<Reply> {
        if at != &self.at {
            return None;
        }
        self.unchanged(files)?;
        let read = |name: &str| {
            let expected = self.entries.get(name)?;
            let (now, bytes) = self.recipe(files, name)?;
            (&now == expected).then_some(bytes)
        };
        let reply = match request {
            Request::AppList(..) => {
                for name in self.entries.keys() {
                    read(name)?;
                }
                Reply::Names(self.entries.keys().cloned().collect())
            }
            Request::AppRead(_, _, name) => Reply::File(read(name)?),
            _ => return None,
        };
        self.unchanged(files)?;
        Some(reply)
    }
}
