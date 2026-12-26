//! What goes along with a question when the wall clock is set.

use std::time::{SystemTime, UNIX_EPOCH};

use sumi_ai::Date;
use sumi_tz::Rule;

/// Local time to the minute, with the short name in force at that instant.
pub struct Clock {
    pub year: i64,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub zone: String,
}

/// A clock before 1 January 2026 UTC is considered unset.
#[must_use]
pub fn clock(wall: SystemTime, zone: &Rule) -> Option<Clock> {
    const SET: u64 = 1_767_225_600;
    let seconds = wall.duration_since(UNIX_EPOCH).ok()?.as_secs();
    if seconds < SET {
        return None;
    }
    let seconds = i64::try_from(seconds).ok()?;
    let local = zone.calendar(seconds);
    Some(Clock {
        year: local.year,
        month: local.month,
        day: local.day,
        hour: local.hour,
        minute: local.minute,
        zone: zone.local(seconds).abbreviation.into(),
    })
}

impl Clock {
    pub(crate) fn date(&self) -> Date<'_> {
        Date {
            year: self.year,
            month: self.month,
            day: self.day,
            hour: self.hour,
            minute: self.minute,
            zone: &self.zone,
        }
    }
}
