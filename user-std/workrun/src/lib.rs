//! Run one pipeline over rows that Kokoro has already kept.
#![cfg_attr(target_os = "sumi", feature(sumi_ext))]

pub mod line;
pub mod wire;

#[cfg(target_os = "sumi")]
mod channel;

#[cfg(target_os = "sumi")]
pub mod client;

#[cfg(target_os = "sumi")]
pub mod guest;

#[cfg(any(test, target_os = "sumi"))]
mod run;
