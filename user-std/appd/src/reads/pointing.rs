//! An old broker drops the optional offer when it writes a fresh description.
//! A new one must also remember *who received it*. No title, text, key or
//! table contents are kept here. See D7y.
use super::*;
use crate::{Instance, Owner, Session};
use sumi_exchange::wire::Message::*;

/// One successful delivery, for immediate use on the reader's sheet lease.
#[derive(Debug, PartialEq, Eq)]
pub struct Bring {
    pub reader: Peer,
    pub owner: Peer,
    pub surface: Surface,
    until: u64,
}
impl Bring {
    /// Waiting for an earlier receipt does not extend the click's lifetime.
    pub fn deadline(&self) -> u64 {
        self.until
    }
}

impl<T> Session<T> {
    /// Even a queued click belongs to the reader, whichever client sent
    /// the last receipt. Check both jobs against this session again.
    pub fn may_bring(
        &self,
        request: &Bring,
        reader: Instance,
        app: Option<&SystemApp>,
        owner: Instance,
        now: u64,
    ) -> bool {
        let live = |instance: Instance, peer: Peer| {
            let who = Owner {
                pid: peer.pid,
                app: peer.app,
                uid: peer.uid,
            };
            instance.session == self.generation
                && peer.session == self.generation
                && self
                    .live
                    .get(&instance)
                    .is_some_and(|job| job.owner == Some(who))
        };
        now < request.until
            && self.check_launch().is_ok()
            && self.sheet == Some(reader)
            && app.is_some_and(|a| a.rights.sheet && a.rights.points)
            && request.surface.session == self.generation
            && reader != owner
            && live(reader, request.reader)
            && live(owner, request.owner)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Target {
    pub(super) reader: Peer,
    owner: Peer,
    surface: Surface,
}
impl Target {
    pub(super) fn of(read: &super::Read) -> Self {
        Self {
            reader: read.reader,
            owner: read.owner,
            surface: read.surface,
        }
    }
    pub(super) fn live(self, apps: &[App]) -> bool {
        self.owner != self.reader
            && self.owner.session == self.reader.session
            && apps.iter().any(|a| a.peer == self.reader)
            && owner(apps, self.surface.window)
                .is_some_and(|(app, surface)| app.peer == self.owner && surface == self.surface)
    }
}

/// A highlight has no reply to the reader. A target echoes it to the
/// broker when consumed. Keep just one in its channel for this window.
/// A later hover may supersede a hover, but cannot undo a click.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Highlight(u16, bool);

#[derive(PartialEq, Eq)]
enum Flight {
    Prepared(Highlight, u64),
    Sent(Highlight),
}

#[derive(Default)]
struct Marks {
    accepted: Vec<u16>,
    flight: Option<Flight>,
    /// A slow target cannot hold a click indefinitely and then take focus.
    scroll: Option<(u16, u64)>,
    hover: Option<u16>,
}
impl Marks {
    fn next(&mut self, target: Target, now: u64) -> Option<Told> {
        if self.flight.is_some() {
            return None;
        }
        let (light, until) = match self.scroll.take() {
            Some((number, until)) if now < until => (Highlight(number, true), until),
            _ => (Highlight(self.hover.take()?, false), 0),
        };
        self.flight = Some(Flight::Prepared(light, until));
        Some((target.owner, Light(target.surface.window, light.0, light.1)))
    }
}

struct Share {
    target: Target,
    offered: Offer,
    /// Some as soon as a list may be in the app, even before its answer.
    marks: Option<Marks>,
}
struct Pending {
    target: Target,
    serial: u64,
    asked: u64,
    numbers: Vec<u16>,
    until: u64,
}

/// Keep no reader or grant after revocation. At most one clear can wait
/// for each living window, even across locks or reader restarts.
struct Clear {
    owner: Peer,
    surface: Surface,
    serial: u64,
    retry_at: u64,
}

#[derive(Default)]
pub(super) struct Pointing {
    /// Prepared by hand_out and consumed by the immediately following send.
    pub(super) delivery: Option<(u64, Target, Offer)>,
    shares: Vec<Share>,
    pending: Option<Pending>,
    clears: Vec<Clear>,
    now: u64,
    /// Identifies a reply in case the reader fails to take it.
    reply: Option<Target>,
    pub(super) extra: Vec<Told>,
}
impl Pointing {
    pub(super) fn awaiting(&self, from: Peer, id: u64) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|p| p.target.owner == from && p.asked == id)
    }
    pub(super) fn deadline(&self) -> u64 {
        self.pending
            .iter()
            .map(|p| p.until)
            .chain(self.clears.iter().map(|c| c.retry_at))
            .min()
            .unwrap_or(u64::MAX)
    }
    pub(super) fn tick(&mut self, now: u64) -> bool {
        self.now = now;
        self.pending.as_ref().is_some_and(|p| now >= p.until)
    }
    pub(super) fn send_clears(&mut self, send: &impl Fn(Peer, Message) -> bool) {
        const RETRY_NS: u64 = 100_000_000;
        self.clears.retain_mut(|c| {
            if self.now < c.retry_at {
                return true;
            }
            if send(c.owner, Point(c.serial, c.surface.window, vec![])) {
                return false;
            }
            c.retry_at = self.now.saturating_add(RETRY_NS);
            true
        });
    }
    fn share(&mut self, target: Target) -> Option<&mut Share> {
        self.shares.iter_mut().find(|s| s.target == target)
    }
    /// Renew the key offer on every read of this window. A failed read
    /// must not leave the old offer usable or remove existing marks.
    pub(super) fn rereading(&mut self, reader: Peer, window: u64) {
        for share in &mut self.shares {
            if share.target.reader == reader
                && share.target.surface.window == window
                && share.offered == Offer::Keyed
            {
                share.offered = Offer::Pointing;
            }
        }
    }
    /// Only the instance that received this offer may use it. The surface on
    /// the request cannot substitute a new owner or a replacement window.
    pub(super) fn keyed(
        &mut self,
        reader: Peer,
        surface: Surface,
        apps: &[App],
    ) -> Result<Peer, ReadError> {
        let Some(share) = self
            .shares
            .iter()
            .find(|s| s.target.reader == reader && s.target.surface == surface)
        else {
            return Err(ReadError::Denied);
        };
        let target = share.target;
        if !target.live(apps) {
            self.shares.retain(|s| s.target != target);
            return Err(ReadError::Gone);
        }
        if share.offered != Offer::Keyed {
            return Err(ReadError::NotDescribed);
        }
        Ok(target.owner)
    }
}

impl Reads {
    /// Whether this instance has received the complete description of this
    /// window in this generation. The right and current owner are checked separately.
    pub fn was_read(&self, reader: Peer, window: u64, generation: u64) -> bool {
        self.points.shares.iter().any(|s| {
            let t = s.target;
            t.reader == reader && t.surface.window == window && t.surface.generation == generation
        })
    }

    pub(super) fn delivered(&mut self, target: Target, offered: Offer) {
        self.points.clears.retain(|c| {
            c.surface.window != target.surface.window
                || (c.owner == target.owner && c.surface == target.surface)
        });
        if let Some(share) = self.points.share(target) {
            share.offered = offered;
            if offered == Offer::Plain {
                self.clear(target);
            }
            return;
        }
        // A reused window number cannot carry an old generation's marks or support.
        self.points
            .shares
            .retain(|s| s.target.surface.window != target.surface.window);
        // One sealed reader, at most three windows for each live app.
        if self.points.shares.len() < 3 * crate::MAX_RUNNING {
            self.points.shares.push(Share {
                target,
                offered,
                marks: None,
            });
        }
    }

    /// Only the target that received the highlight may release its slot.
    fn receipt(
        &mut self,
        from: Peer,
        window: u64,
        light: Highlight,
        protected: bool,
        out: &impl Outside,
    ) -> Option<Told> {
        let share = self
            .points
            .shares
            .iter_mut()
            .find(|s| s.target.owner == from && s.target.surface.window == window)?;
        let marks = share.marks.as_mut()?;
        if marks.flight != Some(Flight::Sent(light)) {
            return None;
        }
        marks.flight = None;
        if protected || !share.target.live(&out.apps()) || !out.calm() {
            marks.hover = None;
            marks.scroll = None;
            return None;
        }
        marks.next(share.target, out.now())
    }

    /// Check the current owner without asking for a window list or a fresh read.
    fn shared_target(
        &self,
        reader: Peer,
        window: u64,
        out: &impl Outside,
    ) -> Result<Target, ReadError> {
        let apps = out.apps();
        if !out.calm() {
            return Err(ReadError::NotNow);
        }
        let (app, surface) = owner(&apps, window).ok_or(ReadError::Gone)?;
        let share = self
            .points
            .shares
            .iter()
            .find(|s| s.target.reader == reader && s.target.surface.window == window);
        let Some(share) = share else {
            return Err(if self.can_describe(app.peer) {
                ReadError::Denied
            } else {
                ReadError::NotDescribed
            });
        };
        if share.target.owner != app.peer
            || share.target.surface != surface
            || !share.target.live(&apps)
        {
            return Err(ReadError::Denied);
        }
        if share.offered == Offer::Plain {
            return Err(ReadError::NotDescribed);
        }
        Ok(share.target)
    }

    pub(super) fn pointing(
        &mut self,
        from: Peer,
        app: Option<&SystemApp>,
        protected: bool,
        m: &Message,
        out: &impl Outside,
    ) -> Option<Told> {
        match m {
            Pointed(id, _) | ReadFailed(id, _) => {
                if !self.points.awaiting(from, *id) {
                    // A late answer from this owner still proves that the
                    // corresponding message has left its channel.
                    if self.owe.contains(&(from, *id)) {
                        self.settle(from, *id);
                    }
                    return None;
                }
                return self.answer_point(m, protected, out);
            }
            Light(window, number, bring) if !app.is_some_and(|a| a.rights.points) => {
                return self.receipt(from, *window, Highlight(*number, *bring), protected, out);
            }
            _ => {}
        }
        let refuse = |why| match m {
            Point(id, ..) => Some((from, ReadFailed(*id, why))),
            _ => None,
        };
        if !app.is_some_and(|a| a.rights.points) {
            return refuse(ReadError::Denied);
        }
        if protected {
            return refuse(ReadError::NotNow);
        }
        let (Point(_, window, _) | Light(window, ..)) = m else {
            return None;
        };
        let t = match self.shared_target(from, *window, out) {
            Ok(t) => t,
            Err(why) => return refuse(why),
        };
        match m {
            Point(serial, window, marks) => {
                if self.points.pending.is_some() {
                    return refuse(ReadError::Busy);
                }
                if self.owe.iter().filter(|(who, _)| *who == t.owner).count() >= OWED {
                    return refuse(ReadError::NoAnswer);
                }
                self.asked += 1;
                self.owe.push((t.owner, self.asked));
                self.points.pending = Some(Pending {
                    target: t,
                    serial: *serial,
                    asked: self.asked,
                    numbers: marks.iter().map(|m| m.number).collect(),
                    until: out.now().saturating_add(ANSWER_NS),
                });
                Some((t.owner, Point(self.asked, *window, marks.clone())))
            }
            Light(_, number, bring) => {
                let marks = self.points.share(t)?.marks.as_mut()?;
                if marks.accepted.is_empty() || (*number != 0 && !marks.accepted.contains(number)) {
                    return None;
                }
                let now = out.now();
                if !*bring || *number == 0 {
                    marks.hover = Some(*number);
                    return marks.next(t, now);
                }
                marks.scroll = Some((*number, now.saturating_add(ANSWER_NS)));
                marks.hover = None;
                let next = marks.next(t, now);
                // Focus follows this reader's latest accepted click, even
                // when the two windows send their receipts out of order.
                for share in &mut self.points.shares {
                    if share.target.reader == from
                        && share.target != t
                        && let Some(other) = &mut share.marks
                    {
                        other.scroll = None;
                    }
                }
                next
            }
            _ => None,
        }
    }

    fn answer_point(&mut self, m: &Message, protected: bool, out: &impl Outside) -> Option<Told> {
        let p = self.points.pending.take()?;
        let t = p.target;
        self.settle(t.owner, p.asked);
        let why = if protected {
            ReadError::NotNow
        } else if out.now() >= p.until {
            ReadError::NoAnswer
        } else if !t.live(&out.apps()) {
            self.points.shares.retain(|s| s.target != t);
            ReadError::Gone
        } else if !out.calm() {
            ReadError::NotNow
        } else if let Some(s) = self.points.share(t).filter(|s| s.offered != Offer::Plain) {
            match m {
                Pointed(_, numbers)
                    if numbers
                        .iter()
                        .enumerate()
                        .all(|(at, n)| p.numbers.contains(n) && !numbers[..at].contains(n)) =>
                {
                    s.marks = (!numbers.is_empty()).then(|| Marks {
                        accepted: numbers.clone(),
                        ..Marks::default()
                    });
                    self.points.reply = Some(t);
                    return Some((t.reader, Pointed(p.serial, numbers.clone())));
                }
                ReadFailed(_, why) => match why {
                    ReadError::Gone | ReadError::NotDescribed | ReadError::NotNow => *why,
                    _ => ReadError::NoAnswer,
                },
                _ => ReadError::Bad,
            }
        } else {
            ReadError::Denied
        };
        self.clear(t);
        Some((t.reader, ReadFailed(p.serial, why)))
    }

    pub(super) fn send_point(
        &mut self,
        to: Peer,
        m: Message,
        send: &impl Fn(Peer, Message) -> bool,
    ) -> Option<Bring> {
        match m {
            Point(id, ..) if self.points.awaiting(to, id) => {
                if send(to, m) {
                    if let Some(p) = &self.points.pending {
                        let t = p.target;
                        // Only a list that reached this window replaces a stalled clear.
                        self.points
                            .clears
                            .retain(|c| c.owner != t.owner || c.surface != t.surface);
                        if let Some(s) = self.points.share(t) {
                            s.marks = Some(Marks::default());
                        }
                    }
                } else {
                    self.owe.retain(|x| *x != (to, id));
                    self.cancel_point(ReadError::NoAnswer);
                }
            }
            Pointed(..) => {
                if let Some(t) = self.points.reply.take()
                    && t.reader == to
                    && !send(to, m)
                {
                    self.clear(t);
                }
            }
            Light(window, number, bring) => {
                let share = self
                    .points
                    .shares
                    .iter_mut()
                    .find(|s| s.target.owner == to && s.target.surface.window == window)?;
                let marks = share.marks.as_mut()?;
                let Some(Flight::Prepared(light, until)) = marks.flight else {
                    return None;
                };
                if light != Highlight(number, bring) {
                    return None;
                }
                marks.flight = None;
                if !send(to, m) {
                    return None;
                }
                marks.flight = Some(Flight::Sent(light));
                return (bring && number != 0).then_some(Bring {
                    reader: share.target.reader,
                    owner: to,
                    surface: share.target.surface,
                    until,
                });
            }
            _ => {}
        }
        None
    }

    fn clear(&mut self, target: Target) {
        if self
            .points
            .share(target)
            .and_then(|s| s.marks.take())
            .is_some()
        {
            self.send_clear(target);
        }
    }
    fn send_clear(&mut self, target: Target) {
        if self
            .points
            .clears
            .iter()
            .any(|c| c.owner == target.owner && c.surface == target.surface)
        {
            return;
        }
        self.asked += 1;
        self.points.clears.push(Clear {
            owner: target.owner,
            surface: target.surface,
            serial: self.asked,
            retry_at: 0,
        });
    }
    pub(super) fn cancel_point(&mut self, why: ReadError) {
        if let Some(p) = self.points.pending.take() {
            self.clear(p.target);
            self.points
                .extra
                .push((p.target.reader, ReadFailed(p.serial, why)));
        }
    }
    pub(super) fn forget_points(&mut self, who: Option<Peer>, why: ReadError) {
        self.points.clears.retain(|c| Some(c.owner) != who);
        let gone = |t: Target| who.is_none_or(|peer| peer == t.owner || peer == t.reader);
        self.points.delivery.take_if(|(_, t, _)| gone(*t));
        self.points.reply.take_if(|t| gone(*t));
        if let Some(p) = self.points.pending.take_if(|p| gone(p.target))
            && Some(p.target.reader) != who
        {
            self.points
                .extra
                .push((p.target.reader, ReadFailed(p.serial, why)));
        }
        for share in std::mem::take(&mut self.points.shares) {
            if !gone(share.target) {
                self.points.shares.push(share);
            } else if Some(share.target.owner) != who && share.marks.is_some() {
                self.send_clear(share.target);
            }
        }
    }

    /// The driver calls this when an app releases an extra window. An
    /// old list must never be cleared on a replacement with the same number.
    pub fn keep_windows(&mut self, app: Peer, live: impl Fn(u64, u64) -> bool) -> Option<Told> {
        let gone = |s: Surface| !live(s.generation, s.window);
        self.points
            .clears
            .retain(|c| c.owner != app || !gone(c.surface));
        let lost = |t: Target| t.owner == app && gone(t.surface);
        self.points.shares.retain(|s| !lost(s.target));
        self.points.delivery.take_if(|(_, t, _)| lost(*t));
        self.points.reply.take_if(|t| lost(*t));
        if let Some(p) = self.points.pending.take_if(|p| lost(p.target)) {
            self.points
                .extra
                .push((p.target.reader, ReadFailed(p.serial, ReadError::Gone)));
        }
        self.read
            .take_if(|r| r.owner == app && gone(r.surface))
            .map(|r| r.refused(ReadError::Gone))
    }
}
