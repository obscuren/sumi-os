//! The marks that a reader puts at things in the app's windows, such as the assistant at the rows that its
//! answer is about. The desktop decides who may do that. The app has no part in it and is not told.
//!
//! The elements keep the marks (`sumi-ui/src/marks.rs`), so they are there as long as their things are. An
//! answer goes out at once and does not wait for the picture: an app that owes answers counts as hung.
use super::describing::Target;
use sumi_exchange::wire::{Mark, Message, ReadError};

/// One echo per window. Retry the echo alone, never the scroll. A new
/// list supersedes it and the broker then starts with an empty slot.
#[derive(Default)]
pub(super) struct Receipts(std::collections::BTreeMap<u64, (u64, Message)>);
impl Receipts {
    pub fn queue(&mut self, receipt: Message) {
        if let Message::Light(window, ..) = receipt {
            self.0.insert(window, (0, receipt));
        }
    }
    pub fn forget(&mut self, window: u64) {
        self.0.remove(&window);
    }
    pub fn deadline(&self) -> u64 {
        self.0
            .values()
            .map(|(due, _)| *due)
            .min()
            .unwrap_or(u64::MAX)
    }
    pub fn retry(&mut self, now: u64, mut send: impl FnMut(&Message) -> bool) {
        const RETRY_NS: u64 = 100_000_000;
        self.0.retain(|_, (due, message)| {
            if now < *due {
                return true;
            }
            if send(message) {
                return false;
            }
            *due = now.saturating_add(RETRY_NS);
            true
        });
    }
}

/// `Message::Point`. A window that is hidden for now takes marks too, and has them when it comes back.
/// `ending` is as in [`Describing::answer`](super::describing::Describing::answer).
pub(super) fn point<'a>(
    serial: u64,
    window: u64,
    marks: &[Mark],
    windows: impl IntoIterator<Item = Target<'a>>,
    ending: bool,
) -> Message {
    let there = Target::named(windows, window).and_then(|mut target| {
        // Shutdown can be cancelled. Retire the previous list without laying out the window
        // or revealing anything about it while the app is ready to end.
        if ending {
            target.scene.point(&[]);
            return Err(ReadError::Gone);
        }
        // Clearing needs no layout. Before the first configuration or while waiting for a
        // document, nothing in the old scene is a valid target either.
        let Some(size) = target.shown.size.filter(|_| !marks.is_empty()) else {
            return Ok(target.scene.point(&[]));
        };
        // A new list replaces the old one even if the current layout cannot be built.
        if let Err(why) = target.refresh(size) {
            target.scene.point(&[]);
            return Err(why);
        }
        Ok(target.scene.point(marks))
    });
    match there {
        Ok(numbers) => Message::Pointed(serial, numbers),
        Err(why) => Message::ReadFailed(serial, why),
    }
}
/// Echo a delivered `Light` to the broker for flow control, even if the mark or window is gone.
/// The reader gets no answer and cannot tell whether the highlight was drawn.
pub(super) fn light<'a>(
    window: u64,
    number: u16,
    bring: bool,
    windows: impl IntoIterator<Item = Target<'a>>,
    ending: bool,
) -> Message {
    if !ending
        && let Ok(target) = Target::named(windows, window)
        && let Some(size) = target.shown.size
        && let Ok(scene) = target.up_to_date(size)
    {
        scene.light(number, bring)
    }
    Message::Light(window, number, bring)
}
#[cfg(test)]
mod tests;
