//! Only the background worker asks the desktop for personal recipes. A
//! missing broker gives the same answer as any other unavailable source.

use sumi_ai::Stop;

#[cfg(target_os = "sumi")]
pub(crate) fn list(stop: &Stop) -> Option<Vec<String>> {
    sumi_exchange::recipes::client::list(|| stop.stopped())
}

#[cfg(target_os = "sumi")]
pub(crate) fn read(name: &str, stop: &Stop) -> Option<Vec<u8>> {
    sumi_exchange::recipes::client::read(name, || stop.stopped())
}

#[cfg(not(target_os = "sumi"))]
pub(crate) fn list(_: &Stop) -> Option<Vec<String>> {
    None
}

#[cfg(not(target_os = "sumi"))]
pub(crate) fn read(_: &str, _: &Stop) -> Option<Vec<u8>> {
    None
}
