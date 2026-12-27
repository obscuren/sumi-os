use crate::conflicts;
use std::collections::BTreeSet;
use sumi_bundle::{
    catalogue::{Catalogue, Origin},
    installation::SYSTEM_APPS,
};
use sumi_exchange::assistant::{same_name, valid_name};
use sumi_proto::{file::StatReply, kind};

const MAX_BYTES: usize = 1024;
// A terminal has no access to the desktop's list of sealed apps.
const SEALED: [&str; SYSTEM_APPS] = ["Suzuri", "Kokoro"];

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    name: String,
}

/// A synthetic directory of a derived namespace can show a subset of
/// the bundles. It has no file identity, even when it opens as a DIR.
pub(super) fn real_directory(stat: StatReply) -> bool {
    stat.kind == kind::DIR && stat.service_id != 0 && stat.file_id != 0
}

/// Read from one opened file, once. A short read, extra byte or changed
/// metadata makes the whole setting unusable.
pub(super) fn contents(
    uid: u32,
    stat: impl Fn() -> Option<StatReply>,
    read: impl FnOnce(&mut [u8]) -> Option<usize>,
) -> Option<Vec<u8>> {
    let before = stat()?;
    if before.kind != kind::FILE || before.uid != uid || before.size > MAX_BYTES as u64 {
        return None;
    }
    let size = before.size as usize;
    let mut bytes = vec![0; size + 1];
    if read(&mut bytes)? != size || stat()? != before {
        return None;
    }
    bytes.truncate(size);
    Some(bytes)
}

pub(super) fn choose(
    home: &str,
    until: u64,
    now: impl Fn() -> u64,
    read: impl FnOnce(&str, u64) -> Option<Vec<u8>>,
    mut scan: impl FnMut(&mut Catalogue, Origin, &str, u64) -> Option<()>,
) -> Option<String> {
    let user = home.strip_prefix("/home/")?;
    if user.contains('/') || !sumi_bundle::relative_path(user) || now() >= until {
        return None;
    }
    let bytes = read(&format!("{home}/.config/sumi/assistant.toml"), until)?;
    let Settings { name } = toml::from_str(str::from_utf8(&bytes).ok()?).ok()?;
    if !valid_name(&name) || SEALED.iter().any(|app| same_name(&name, app)) {
        return None;
    }

    let mut apps = Catalogue::default();
    for (origin, path) in [
        (Origin::System, "/applications"),
        (Origin::Home, &format!("{home}/applications")),
    ] {
        if now() >= until {
            return None;
        }
        scan(&mut apps, origin, path, until)?;
        if !apps.online(origin) || !apps.rejected(origin).is_empty() {
            return None;
        }
    }
    let mut ids = BTreeSet::new();
    for app in apps.list(Origin::System).chain(apps.list(Origin::Home)) {
        if !ids.insert(&app.manifest.application.id) || conflicts(&name, app) {
            return None;
        }
    }
    (now() < until).then_some(name)
}

#[cfg(test)]
mod tests;
