//! How an app asks the desktop which windows are there, what is in one of them, and which rows of a
//! table in it are these, and how it points at something there. `describing`, `finding` and `pointing` have
//! the other side of it: what an app answers.
//!
//! **One request is under way at a time**, and the others wait in line. The app's callbacks are only
//! called from the run loop, one in each round, so that one that asks again at once can't keep the
//! window from its input.
//!
//! What comes back was made by another program. [`Assembler`] checks it, and what it refuses is
//! gone at once.
use super::*;
use std::{cell::RefCell, collections::VecDeque, result::Result as StdResult};
use sumi_exchange::{
    find::{self, Found, Query, Refused},
    semantics::{Assembler, Offer, Snapshot},
    wire::{MARKS, Mark},
};
#[cfg(any(test, target_os = "sumi"))]
use sumi_exchange::{semantics::Surface, wire::Message};

/// For each request, from the first round of the loop after the call to the answer.
#[cfg(any(test, target_os = "sumi"))]
const WAIT_NS: u64 = 3_000_000_000;
/// The same for a search. The app has 3 seconds to find it, and the desktop one more to fetch it.
#[cfg(any(test, target_os = "sumi"))]
const FIND_NS: u64 = 5_000_000_000;
/// A choice that waits behind a slow read should not move focus seconds later.
#[cfg(any(test, target_os = "sumi"))]
const BRING_NS: u64 = 1_000_000_000;
/// How often a request that is over its time still waits for what lies in the channel, once in each
/// round of the loop. A channel holds 64 messages. The loop takes one a round, and those of the
/// window go first.
#[cfg(any(test, target_os = "sumi"))]
const LOOKS: u16 = 256;
/// As many as there are windows in a list, so an app can ask for all of them at once.
const WAITING: usize = 8;

type Done<T> = Box<dyn FnOnce(StdResult<T, ReadError>)>;
/// A callback with its answer.
type Told = Box<dyn FnOnce()>;
/// The generation and window number within one desktop session.
type Identity = (u64, u64);
/// The connection to the desktop.
#[cfg(any(test, target_os = "sumi"))]
#[derive(Clone, Copy)]
pub(super) struct Desktop<'a> {
    pub session: u64,
    /// Whether the message went out.
    pub send: &'a dyn Fn(&Message) -> bool,
    /// Something lies in the channel.
    pub unread: &'a dyn Fn() -> bool,
}

/// Asks the desktop which windows are open, and what is in one of them. Get it from
/// [`App::reader`]. Its clones are the same reader, for the UI thread only.
///
/// **The desktop decides who may read.** An ordinary app gets [`ReadError::Denied`] and lives on, and
/// so does a program that the desktop did not start, such as one from a shell. Of the programs of
/// Sumi only the assistant may read. There is no permission that an app could ask for.
///
/// The callback gets the answer on the UI thread, after the call and never within it. That takes 3
/// seconds at most, also if the request had to wait for others. A search ([`find`](Self::find)) takes 5
/// seconds at most, and what is asked after it can have to wait that much longer. Else it takes longer
/// only while the app keeps its UI thread busy, or is ready to end and waits for the other apps. If the
/// app's main window closes before that, the callback is dropped and not called. At most 8 requests that
/// expect answers can wait, the one under way included. The next one gets [`ReadError::Busy`].
///
/// If there is no answer, a person wants to know why. For example:
///
/// - `Denied`: "I may not look at other windows." Also if the connection to the desktop has ended.
/// - `Gone`: "That window is closed."
/// - `NotDescribed`: "That app does not say what is in its window."
/// - `NoAnswer`: "That app is not answering. Try again." It can also be the desktop that does not
///   answer, or takes no more messages.
/// - `NotNow`: "I can't see that window now." It is hidden, the screen is locked, or your own window
///   is not in front. A dialog or a menu of your own window is enough for that.
/// - `Bad`: "That app gave a description that makes no sense."
/// - `Busy`: "I have looked at too many windows. Try again in a moment." The desktop reads 48 in ten
///   seconds at most, searches included.
///
/// ```
/// use kami::{ReadError, prelude::*};
/// let app = App::new("Assistant");
/// let (reader, said) = (app.reader(), State::new(String::new()));
/// let app = app.window("Assistant", move |_| {
///     let (reader, out) = (reader.clone(), said.clone());
///     let look = move || {
///         let (next, out) = (reader.clone(), out.clone());
///         reader.windows(move |rows| match rows.as_deref() {
///             Ok([first, ..]) => next.read(first, move |window| {
///                 out.set(match window {
///                     Ok(window) => format!("There are {} things in it.", window.nodes.len()),
///                     Err(ReadError::NotNow) => "I can't see that window now.".into(),
///                     Err(_) => "I could not read that window.".into(),
///                 })
///             }),
///             Ok([]) => out.set("There is no window.".into()),
///             Err(ReadError::Denied) => out.set("I may not look at other windows.".into()),
///             Err(_) => out.set("I can't see the windows now.".into()),
///         })
///     };
///     Column::new((Button::new("Look", look), Text::new(said.get())))
/// });
/// ```
#[derive(Clone, Default)]
pub struct Reader(Rc<RefCell<Line>>);

#[cfg_attr(not(any(test, target_os = "sumi")), allow(dead_code))]
struct Description {
    identity: Identity,
    offer: Offer,
    /// A temporary refusal can leave an earlier mark usable while a
    /// fresh search has to wait for another complete read.
    searchable: bool,
}

#[derive(Default)]
#[cfg_attr(not(any(test, target_os = "sumi")), allow(dead_code))]
struct Line {
    /// The first one is under way, or is the next to be sent.
    requests: VecDeque<Request>,
    ready: VecDeque<Told>,
    serial: u64,
    session: Option<u64>,
    /// What this desktop delivered in each complete description. Even a
    /// plain description identifies a window we can search without keys.
    offers: VecDeque<Description>,
    /// The windows marked for one answer can fall outside the next eight
    /// listed windows. Retain their identities for clearing alone.
    marked: VecDeque<Identity>,
    /// A callback has run. It can have done anything, so the loop looks at all once more before it
    /// waits.
    again: bool,
    closed: bool,
}
#[cfg_attr(not(any(test, target_os = "sumi")), allow(dead_code))]
struct Request {
    serial: u64,
    wish: Wish,
    /// The desktop owes an answer.
    asked: bool,
    until: Option<u64>,
    /// See `LOOKS`.
    looks: u16,
}
#[cfg_attr(not(any(test, target_os = "sumi")), allow(dead_code))]
enum Wish {
    List(Done<Vec<WindowRow>>),
    Window {
        identity: Identity,
        /// The part that is wanted next.
        part: u16,
        /// From the first question on.
        set: Option<Box<Assembler>>,
        done: Done<Snapshot>,
    },
    Rows {
        identity: Identity,
        with_keys: bool,
        /// Goes along with each part.
        query: Query,
        part: u16,
        set: Option<Search>,
        done: Done<(find::Answer, find::PageKeys)>,
    },
    Marks {
        identity: Identity,
        marks: Vec<Mark>,
        done: Done<Vec<u16>>,
    },
    Light {
        identity: Identity,
        number: u16,
        bring: bool,
    },
}
/// The first part fixes the protocol for the whole reply.
#[cfg_attr(not(any(test, target_os = "sumi")), allow(dead_code))]
enum Search {
    Plain(find::Assembler),
    Keyed(Box<find::KeyedAssembler>),
}
#[cfg(any(test, target_os = "sumi"))]
impl Search {
    fn push(
        &mut self,
        bytes: &[u8],
        query: &Query,
    ) -> sumi_exchange::Result<Option<(find::Answer, find::PageKeys)>> {
        let set = match self {
            Self::Plain(set) => set,
            Self::Keyed(set) => return set.push(bytes),
        };
        let Some(answer) = set.push(bytes)? else {
            return Ok(None);
        };
        match &answer {
            Ok(found) => found.answers(query)?,
            Err(refused) => refused.answers(query)?,
        }
        Ok(Some((answer, find::PageKeys::default())))
    }
}
impl Wish {
    fn refused(self, why: ReadError) -> Told {
        match self {
            Self::List(done) => Box::new(move || done(Err(why))),
            Self::Window { done, .. } => Box::new(move || done(Err(why))),
            Self::Rows { done, .. } => Box::new(move || done(Err(why))),
            Self::Marks { done, .. } => Box::new(move || done(Err(why))),
            Self::Light { .. } => Box::new(|| ()),
        }
    }
    fn has_answer(&self) -> bool {
        !matches!(self, Self::Light { .. })
    }
}

impl App {
    /// To ask which windows are open and what is in them. The desktop allows that to few programs,
    /// see [`Reader`].
    pub fn reader(&self) -> Reader {
        self.reader.clone()
    }
}
impl Reader {
    /// Ask for the windows that are open.
    pub fn windows(&self, done: impl FnOnce(StdResult<Vec<WindowRow>, ReadError>) + 'static) {
        self.ask(Wish::List(Box::new(done)))
    }
    /// Ask what is in the window of this row.
    pub fn read(
        &self,
        window: &WindowRow,
        done: impl FnOnce(StdResult<Snapshot, ReadError>) + 'static,
    ) {
        self.ask(Wish::Window {
            identity: (window.generation, window.window),
            part: 0,
            set: None,
            done: Box::new(done),
        })
    }
    /// Ask which rows of a table in this window are these, of all that it has, also those out of view. The
    /// app looks for them, and nothing moves in its window. The table and its columns go by their numbers in
    /// the last description of the window, so [`read`](Self::read) it first.
    ///
    /// The callback gets one of three:
    ///
    /// - `Ok(Ok(found))`: the answer. [`Found::page`] has the rows that were asked for. Look at
    ///   [`Found::complete`], which is false if the time was not enough for all rows, and tell the person of
    ///   [`Found::unknown`] if it is not 0: those rows could match too.
    /// - `Ok(Err(refused))`: the question has no answer, and [`Refused`] says why. After
    ///   [`Refused::Changed`], when the rows changed during the search, ask again.
    /// - `Err(why)`: there was nobody to ask, as in [`read`](Self::read). [`ReadError::NotDescribed`] is that
    ///   this app cannot search its tables, or not this one.
    ///
    /// The texts in it are those of the app, and it alone knows whether they are true.
    ///
    /// ```
    /// use kami::{Reader, WindowRow, find::{By, Query}};
    /// /// The customer with the largest total, if it is only one.
    /// fn largest(reader: &Reader, window: &WindowRow, table: u64, total: u64) {
    ///     let query = Query {
    ///         table,
    ///         sort: Some((By::Column(total), true)),
    ///         first: 2,
    ///         ..Query::default()
    ///     };
    ///     reader.find(window, query.clone(), move |found| match found {
    ///         Ok(Ok(found)) if found.shares_first == 1 => {
    ///             println!("{}", found.page(&query)[0][1].text)
    ///         }
    ///         Ok(Ok(_)) => println!("There is no single largest one, or I could not look at all."),
    ///         Ok(Err(_)) => println!("I can't sort by that."),
    ///         Err(_) => println!("I can't look at that window now."),
    ///     })
    /// }
    /// ```
    pub fn find(
        &self,
        window: &WindowRow,
        query: Query,
        done: impl FnOnce(StdResult<StdResult<Found, Refused>, ReadError>) + 'static,
    ) {
        self.search(
            window,
            query,
            false,
            Box::new(move |result| done(result.map(|(answer, _)| answer))),
        )
    }
    /// Internal to Kokoro. Ask about the same window and generation as a
    /// completed [read](Self::read) on this desktop. Without that read the
    /// request fails locally with [`ReadError::NotDescribed`]. If either
    /// endpoint offered only plain searches, use [`find`](Self::find)'s
    /// protocol and return an empty list of keys.
    ///
    /// The keys go with this page alone. Keep them out of model text and
    /// saved rows. A key gives no permission to act on a row. Check it
    /// against the live window with [`point`](Self::point) before showing a mark.
    pub fn find_with_keys(
        &self,
        window: &WindowRow,
        query: Query,
        done: impl FnOnce(StdResult<(find::Answer, find::PageKeys), ReadError>) + 'static,
    ) {
        self.search(window, query, true, Box::new(done))
    }
    fn search(
        &self,
        window: &WindowRow,
        query: Query,
        with_keys: bool,
        done: Done<(find::Answer, find::PageKeys)>,
    ) {
        if query.check().is_err() {
            return self.tell(Box::new(move || {
                done(Ok((Err(Refused::NoColumn(0)), find::PageKeys::default())))
            }));
        }
        self.ask(Wish::Rows {
            identity: (window.generation, window.window),
            with_keys,
            query,
            part: 0,
            set: None,
            done,
        })
    }
    /// Internal to Kokoro. Unless a complete [read](Self::read) of this window and
    /// generation offered pointing through the broker, a valid request gives
    /// [`ReadError::NotDescribed`] locally. No message goes out. Bypassing
    /// this check can cause the broker to end the app, losing unsaved work.
    ///
    /// Replace the numbered marks in this window. An empty list clears them all. A mark names
    /// an element from the last [`read`](Self::read) and optionally a row key. It follows that
    /// row through scrolling and sorting. Marks never authorize an action. An app can draw its own.
    ///
    /// The callback gets the accepted numbers without reasons for omissions. A terminal has
    /// no such elements and accepts none. More than 64 marks or a zero window, element or
    /// mark number give [`ReadError::Bad`] locally.
    pub fn point(
        &self,
        window: &WindowRow,
        marks: Vec<Mark>,
        done: impl FnOnce(StdResult<Vec<u16>, ReadError>) + 'static,
    ) {
        let wrong = window.window == 0
            || marks.len() > MARKS
            || marks.iter().any(|m| m.number == 0 || m.spot.node == 0);
        let wish = Wish::Marks {
            identity: (window.generation, window.window),
            marks,
            done: Box::new(done),
        };
        if wrong {
            return self.tell(wish.refused(ReadError::Bad));
        }
        self.ask(wish)
    }
    /// Internal to Kokoro. Without a [read](Self::read) offering pointing for
    /// this window and generation nothing goes out.
    /// A direct send can cause the broker to end the app, as for [`point`](Self::point).
    ///
    /// Highlight one mark, or clear the highlight with 0. With `bring`, a nonzero
    /// mark requests scrolling and activation of its window, which can switch desktops.
    /// The reader drops such a request if it waits a second in the local queue.
    /// This follows the preceding [`point`](Self::point) and expects no reply. For each window
    /// the queue keeps the last highlight and the last request to scroll. It drops the oldest
    /// of these messages if more than eight would wait.
    pub fn light(&self, window: &WindowRow, number: u16, bring: bool) {
        if window.window == 0 {
            return;
        }
        let identity = (window.generation, window.window);
        // Zero always clears the highlight. It cannot replace a queued click.
        let bring = bring && number != 0;
        // Leaving a mark just after pressing it should still scroll to it.
        let superseded = |r: &Request| {
            matches!(r.wish, Wish::Light { identity: same, bring: scrolls, .. }
                if same == identity && (bring || !scrolls))
        };
        self.0.borrow_mut().requests.retain(|r| !superseded(r));
        self.ask(Wish::Light {
            identity,
            number,
            bring,
        })
    }
    /// An answer that needs no question to the desktop.
    fn tell(&self, told: Told) {
        let mut line = self.0.borrow_mut();
        if !line.closed {
            return line.ready.push_back(told);
        }
        // Dropping it runs code of the app, see `ask`.
        drop(line);
        drop(told)
    }
    fn ask(&self, wish: Wish) {
        let mut line = self.0.borrow_mut();
        if line.closed {
            // Dropping a callback runs code of the app, which may call the reader.
            drop(line);
            return drop(wish);
        }
        // Those that nobody waits for take no place from the others.
        let same = |r: &&Request| r.wish.has_answer() == wish.has_answer();
        if line.requests.iter().filter(same).count() == WAITING {
            if wish.has_answer() {
                return line.ready.push_back(wish.refused(ReadError::Busy));
            }
            // Nobody would hear that a light is refused, and the last one is where the person points now.
            if let Some(oldest) = line.requests.iter().position(|r| !r.wish.has_answer()) {
                line.requests.remove(oldest);
            }
        }
        line.serial += 1;
        let serial = line.serial;
        line.requests.push_back(Request {
            serial,
            wish,
            asked: false,
            until: None,
            looks: 0,
        })
    }
}
/// For the run loop.
#[cfg(any(test, target_os = "sumi"))]
impl Reader {
    /// Call this once in each round, but not while the app is ready to end, as it does not change
    /// any more then. Without a connection there is no `desktop`.
    pub(super) fn turn(&self, now: u64, desktop: Option<Desktop<'_>>) {
        let told = {
            let mut line = self.0.borrow_mut();
            line.go_on(now, desktop);
            let told = line.ready.pop_front();
            line.again = told.is_some();
            told
        };
        // The line is as it should be by now, so the callback may ask, close the window or panic.
        if let Some(told) = told {
            told()
        }
    }
    /// What the desktop answers. The next `turn` tells the app.
    pub(super) fn receive(&self, message: Message) {
        use Message::*;
        let (WindowRows(serial, _)
        | ReadPart(serial, _)
        | SeekPart(serial, _)
        | Pointed(serial, _)
        | ReadFailed(serial, _)) = &message
        else {
            return;
        };
        let mut line = self.0.borrow_mut();
        // It can also be for one that has had no answer in time.
        if line.requests.front().is_none_or(|r| r.serial != *serial) {
            return;
        }
        let Some(mut request) = line.requests.pop_front() else {
            return;
        };
        let told: Told = match (request.wish, message) {
            (wish, ReadFailed(_, why)) => line.refused(wish, why),
            (wish, _) if !request.asked => line.refused(wish, ReadError::Bad),
            (Wish::List(done), WindowRows(_, rows)) => {
                line.marked.retain(|&(generation, window)| {
                    rows.iter().all(|row| {
                        row.window != window || (row.describes && row.generation == generation)
                    })
                });
                line.offers.retain(|description| {
                    rows.iter().any(|row| {
                        row.describes && (row.generation, row.window) == description.identity
                    })
                });
                Box::new(move || done(Ok(rows)))
            }
            (
                Wish::Window {
                    identity,
                    part,
                    set: Some(mut set),
                    done,
                },
                ReadPart(_, bytes),
            ) => match set.push_with_offer(&bytes) {
                Ok(None) => {
                    request.asked = false;
                    request.wish = Wish::Window {
                        identity,
                        part: part + 1,
                        set: Some(set),
                        done,
                    };
                    return line.requests.push_front(request);
                }
                Ok(Some((snapshot, offered))) => {
                    // This read replaces an earlier offer, even for the same window number.
                    line.offers.retain(|old| old.identity.1 != identity.1);
                    line.marked.retain(|&old| {
                        old.1 != identity.1 || (offered != Offer::Plain && old == identity)
                    });
                    if line.offers.len() == WAITING {
                        line.offers.pop_front();
                    }
                    line.offers.push_back(Description {
                        identity,
                        offer: offered,
                        searchable: true,
                    });
                    Box::new(move || done(Ok(snapshot)))
                }
                Err(_) => {
                    line.offers.retain(|old| old.identity.1 != identity.1);
                    Box::new(move || done(Err(ReadError::Bad)))
                }
            },
            (
                Wish::Rows {
                    identity,
                    with_keys,
                    query,
                    part,
                    set: Some(mut set),
                    done,
                },
                SeekPart(_, bytes),
            ) => match set.push(&bytes, &query) {
                Ok(None) => {
                    request.asked = false;
                    request.wish = Wish::Rows {
                        identity,
                        with_keys,
                        query,
                        part: part + 1,
                        set: Some(set),
                        done,
                    };
                    return line.requests.push_front(request);
                }
                Ok(Some(result)) => Box::new(move || done(Ok(result))),
                Err(_) => Box::new(move || done(Err(ReadError::Bad))),
            },
            (
                Wish::Marks {
                    identity,
                    marks,
                    done,
                },
                Pointed(_, numbers),
            ) => {
                let mut asked: BTreeSet<u16> = marks.iter().map(|mark| mark.number).collect();
                let fits = numbers.iter().all(|number| asked.remove(number));
                if fits {
                    line.marked.retain(|old| *old != identity);
                    if !numbers.is_empty() {
                        if line.marked.len() == WAITING {
                            line.marked.pop_front();
                        }
                        line.marked.push_back(identity);
                    }
                }
                Box::new(move || done(fits.then_some(numbers).ok_or(ReadError::Bad)))
            }
            (wish, _) => line.refused(wish, ReadError::Bad),
        };
        line.ready.push_back(told)
    }
    /// Call `turn` then, also if nothing else happens. 0 is at once. `ending` is that the app is
    /// ready to end.
    pub(super) fn deadline(&self, ending: bool) -> u64 {
        let line = self.0.borrow();
        if ending {
            return u64::MAX;
        }
        // The time of a new one begins with the next turn, also if it has to wait for others.
        let new = line.requests.back().is_some_and(|r| r.until.is_none());
        if line.again || new || !line.ready.is_empty() {
            return 0;
        }
        let first = line.requests.front();
        first.map_or(u64::MAX, |r| r.until.filter(|_| r.asked).unwrap_or(0))
    }
    /// The window is closed. Nobody is told anything any more.
    pub(super) fn close(&self) {
        let closed = Line {
            closed: true,
            ..Line::default()
        };
        // Out of the cell first, see `ask`.
        drop(self.0.replace(closed))
    }
}
#[cfg(any(test, target_os = "sumi"))]
impl Line {
    fn refused(&mut self, wish: Wish, why: ReadError) -> Told {
        // A temporary refusal (for example after losing focus) must still allow clearing marks.
        use ReadError::*;
        match (&wish, why) {
            (Wish::Window { identity, .. }, NotNow | Busy | NoAnswer) => {
                if let Some(old) = self
                    .offers
                    .iter_mut()
                    .find(|old| old.identity.1 == identity.1)
                {
                    old.searchable = false;
                }
            }
            (Wish::Window { identity, .. }, _) => {
                self.offers.retain(|old| old.identity.1 != identity.1);
                // A failed layout can leave the old marks on a live window.
                // A clear still goes through the broker's identity checks.
                if why == Gone {
                    self.marked.retain(|old| old != identity);
                }
            }
            (Wish::Marks { identity, .. }, Gone | Denied | NotDescribed) => {
                self.offers.retain(|old| old.identity != *identity);
                self.marked.retain(|old| old != identity);
            }
            (Wish::Rows { identity, .. }, Gone) => {
                self.offers.retain(|old| old.identity.1 != identity.1);
                self.marked.retain(|old| old.1 != identity.1);
            }
            (
                Wish::Rows {
                    identity,
                    with_keys: true,
                    ..
                },
                NotDescribed | Denied,
            ) => {
                // A window can support marks without supporting search.
                if why == Denied {
                    self.offers.retain(|old| old.identity != *identity);
                } else if let Some(old) =
                    self.offers.iter_mut().find(|old| old.identity == *identity)
                {
                    old.searchable = false;
                }
            }
            _ => {}
        }
        wish.refused(why)
    }
    /// Ends what has waited too long, and asks for what is next.
    fn go_on(&mut self, now: u64, desktop: Option<Desktop<'_>>) {
        let session = desktop.map(|d| d.session);
        if self.session != session {
            self.session = session;
            self.offers.clear();
            self.marked.clear();
            // Never finish the old desktop's partial answer on a replacement connection.
            if self.requests.front().is_some_and(|r| !r.is_new())
                && let Some(request) = self.requests.pop_front()
            {
                self.ready
                    .push_back(request.wish.refused(ReadError::NoAnswer));
            }
        }
        // Reads after a search have their whole time once that is over.
        // A click starts its own clock even while the search is busy.
        let mut from = now;
        for request in &mut self.requests {
            if matches!(
                request.wish,
                Wish::Light {
                    bring: true,
                    number: 1..,
                    ..
                }
            ) {
                request.until.get_or_insert(now.saturating_add(BRING_NS));
                continue;
            }
            let search = matches!(request.wish, Wish::Rows { .. });
            let wait = if search { FIND_NS } else { WAIT_NS };
            let until = *request.until.get_or_insert(from.saturating_add(wait));
            if search {
                from = from.max(until)
            }
        }
        while let Some(request) = self.requests.front_mut() {
            let description =
                |target: &Identity| self.offers.iter().find(|old| old.identity == *target);
            let support = match &request.wish {
                Wish::Rows {
                    identity,
                    with_keys: true,
                    ..
                } => description(identity)
                    .filter(|old| old.searchable)
                    .map(|old| old.offer),
                Wish::Marks {
                    identity, marks, ..
                } if marks.is_empty() && self.marked.contains(identity) => Some(Offer::Pointing),
                Wish::Marks { identity, .. } | Wish::Light { identity, .. } => {
                    description(identity)
                        .map(|old| old.offer)
                        .filter(|o| *o != Offer::Plain)
                }
                _ => Some(Offer::Plain),
            };
            // An unknown message can cause the broker to end this app.
            // Refuse locally, leaving subsequent reads in the queue.
            if desktop.is_some() && support.is_none() {
                if let Some(request) = self.requests.pop_front()
                    && request.wish.has_answer()
                {
                    self.ready
                        .push_back(request.wish.refused(ReadError::NotDescribed));
                }
                continue;
            }
            let waits = match desktop {
                None => false,
                // The first one has waited longest. If the app was busy, the answer can lie there.
                Some(desktop) if request.until.is_some_and(|until| now >= until) => {
                    request.looks += 1;
                    request.asked && request.looks <= LOOKS && (desktop.unread)()
                }
                Some(_) if request.asked => true,
                Some(desktop) => request.send(desktop, support == Some(Offer::Keyed)),
            };
            // A highlight never waits for a reply or schedules a callback, even on failure.
            if !request.wish.has_answer() {
                self.requests.pop_front();
                continue;
            }
            if waits {
                return;
            }
            let why = if desktop.is_none() && request.is_new() {
                ReadError::Denied
            } else {
                ReadError::NoAnswer
            };
            if let Some(request) = self.requests.pop_front() {
                let told = self.refused(request.wish, why);
                self.ready.push_back(told)
            }
        }
    }
}
#[cfg(any(test, target_os = "sumi"))]
impl Request {
    /// Nothing was sent for it.
    fn is_new(&self) -> bool {
        let begun = matches!(
            self.wish,
            Wish::Window { set: Some(_), .. } | Wish::Rows { set: Some(_), .. }
        );
        !self.asked && !begun
    }
    fn send(&mut self, desktop: Desktop<'_>, keyed: bool) -> bool {
        let message = match &mut self.wish {
            Wish::List(_) => Message::Windows(self.serial),
            Wish::Window {
                identity: (generation, window),
                part,
                set,
                ..
            } => {
                set.get_or_insert_with(|| {
                    Box::new(Assembler::new(Surface {
                        session: desktop.session,
                        generation: *generation,
                        window: *window,
                    }))
                });
                Message::Read(self.serial, *window, *part)
            }
            Wish::Rows {
                identity: (generation, window),
                query,
                part,
                set,
                ..
            } => {
                if set.is_none() {
                    *set = Some(if keyed {
                        let Ok(reader) = find::KeyedAssembler::new(query) else {
                            return false;
                        };
                        Search::Keyed(Box::new(reader))
                    } else {
                        Search::Plain(find::Assembler::new())
                    });
                }
                if matches!(set, Some(Search::Keyed(_))) {
                    let surface = Surface {
                        session: desktop.session,
                        generation: *generation,
                        window: *window,
                    };
                    Message::SeekWithKeys(self.serial, surface, *part, query.clone())
                } else {
                    Message::Seek(self.serial, *window, *part, query.clone())
                }
            }
            Wish::Marks {
                identity: (_, window),
                marks,
                ..
            } => Message::Point(self.serial, *window, marks.clone()),
            Wish::Light {
                identity: (_, window),
                number,
                bring,
            } => Message::Light(*window, *number, *bring),
        };
        self.asked = (desktop.send)(&message);
        self.asked
    }
}
#[cfg(test)]
mod tests;
