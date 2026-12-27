//! Read the assistant's name for a desktop session or a terminal question.
#![cfg_attr(target_os = "sumi", feature(sumi_ext))]

use sumi_bundle::catalogue::Entry;
use sumi_exchange::assistant::same_name;

#[cfg(target_os = "sumi")]
mod guest;
#[cfg(target_os = "sumi")]
pub use guest::configured;
#[cfg(any(target_os = "sumi", test))]
mod reader;

/// One deadline for reading the setting and looking for collisions.
pub const READ_NS: u64 = 250_000_000;

/// Compare both names a person can use for a bundle. The desktop also checks
/// the entries it kept for running copies whose files may have changed.
pub fn conflicts(name: &str, app: &Entry) -> bool {
    same_name(name, &app.manifest.application.name)
        || app
            .location
            .directory
            .strip_suffix(".app")
            .is_some_and(|stem| same_name(name, stem))
}
