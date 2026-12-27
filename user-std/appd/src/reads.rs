//! One window, or what was found in one of its tables, on its way from the app that owns it to the
//! program that reads it. Here is what may be asked, by whom, and what goes on to whom. `driver/desktop/clients.rs` sends and receives.
//!
//! The reader and the app do not trust each other, and `appd` trusts neither. **What goes on to the
//! reader is written anew** from the checked description or answer, and never the bytes of the app: a
//! part can have records of a later version, which the check skips unread.
//!
//! **A search is a read** with a question in it, under the same rules. Only its messages, its time and
//! its check are its own.
//!
//! **One window is read at a time,** and nothing here waits. A read has a time for each of its two
//! halves, and [`Reads::expire`] ends it.
use crate::system::SystemApp;
use std::collections::VecDeque;
use sumi_abi::Error;
use sumi_exchange::{
    Peer,
    find::{self, Query},
    semantics::{Assembler, Offer, Surface},
    wire::{Message, ReadError, WindowRow},
};
use sumi_proto::{ACCESS_DENIED, Status, UNAVAILABLE, from_error, window::listing::Row};

mod pointing;
pub use pointing::Bring;

/// The app has so long from the first question to its last part.
pub const ANSWER_NS: u64 = 1_000_000_000;
/// To search a table the app has so long, up to the first part of its answer. By then all is found, so
/// it has `ANSWER_NS` for the other parts together.
pub const FIND_NS: u64 = 3_000_000_000;
/// Then the reader has so long to fetch all parts.
pub const FETCH_NS: u64 = 2_000_000_000;
/// How long `windowd` may take to give the list, or to say whether the reader is in front.
pub const FRONT_NS: u64 = 500_000_000;
/// In any `SPAN_NS` apps are asked for so many descriptions and searches at most. One of 5,000 elements takes an
/// app about 6 ms, so a reader in a loop costs it about 3 % of its time. A person does not get there: a
/// list has 8 windows, so all of them can be read six times.
const READS: usize = 48;
const SPAN_NS: u64 = 10_000_000_000;

/// An app that owes so many answers is not asked again. What a hung app does not take stays in its
/// channel. If its 64 places are full, the app is ended when it wakes and asks for something. One debt
/// does not count for much: an app drops an answer if there is no room or no memory for it.
const OWED: usize = 8;

/// To whom it goes, and what.
pub type Told = (Peer, Message);

/// Whether the program may ask at all, and whether now. `app` is what the running copy was started
/// from, `None` for an ordinary app. `protected` is that the screen is locked or the session ends.
/// Who may never ask does not learn more than that.
pub fn allowed(app: Option<&SystemApp>, protected: bool) -> Result<(), ReadError> {
    if !app.is_some_and(|app| app.rights.reads_windows) {
        return Err(ReadError::Denied);
    }
    if protected {
        return Err(ReadError::NotNow);
    }
    Ok(())
}

/// An app that runs, as `driver` has it.
pub struct App {
    pub peer: Peer,
    /// As the manifest says it.
    pub name: Option<String>,
    /// The generation and the number of each of its windows, also of its extra ones.
    pub windows: Vec<(u64, u64)>,
}
/// What only the system can say. Nothing here waits for an app, but `windowd` may take `FRONT_NS` for
/// each question.
pub trait Outside {
    fn apps(&self) -> Vec<App>;
    /// The windows beside the one that asks.
    fn windows(&self) -> Result<Vec<Row>, Status>;
    /// Whether the first window is in front. Stop waiting at the earlier
    /// of the read deadline and the usual foreground timeout.
    fn active(&self, reader: Peer, until: u64) -> bool;
    /// Both jobs and exchanges and the owner's exact window are still connected.
    /// The tracked windows in `apps` can outlive a close until the next reap.
    fn live(&self, reader: Peer, owner: Peer, surface: Surface) -> bool;
    /// Nothing waits that could tell of a lock.
    fn calm(&self) -> bool;
    fn now(&self) -> u64;
}
/// The time, if the reader is in front and nothing is locked. A lock that came while `windowd` was
/// asked counts, so that is looked at last.
fn front(
    reader: Peer,
    target: Option<(Peer, Surface)>,
    until: u64,
    out: &impl Outside,
) -> Result<u64, ReadError> {
    if !out.active(reader, until) {
        return Err(if out.now() >= until {
            ReadError::NoAnswer
        } else {
            ReadError::NotNow
        });
    }
    // Either exchange or the lease may have closed while windowd was answering.
    let live = target.is_none_or(|(owner, surface)| out.live(reader, owner, surface));
    if !out.calm() {
        return Err(ReadError::NotNow);
    }
    if !live {
        return Err(ReadError::Gone);
    }
    Ok(out.now())
}
/// Whether the message is for [`Reads::message`].
pub fn concerns(m: &Message) -> bool {
    use Message::*;
    matches!(
        m,
        Windows(_)
            | Read(..)
            | Seek(..)
            | SeekWithKeys(..)
            | Described(..)
            | Found(..)
            | ReadFailed(..)
            | Point(..)
            | Pointed(..)
            | Light(..)
    )
}
/// The app of a window and what it is called there, by the window's number.
fn owner(apps: &[App], window: u64) -> Option<(&App, Surface)> {
    apps.iter().find_map(|app| {
        let (generation, window) = *app.windows.iter().find(|(_, its)| *its == window)?;
        let surface = Surface {
            session: app.peer.session,
            generation,
            window,
        };
        Some((app, surface))
    })
}
/// What is known of a window whose app `appd` has started.
struct Known {
    app: String,
    describes: bool,
    generation: u64,
}
/// The answer to a question for the windows. `rows` is what `windowd` said. `known` finds a window by
/// its number.
fn list(
    serial: u64,
    rows: Result<Vec<Row>, Status>,
    known: impl Fn(u64) -> Option<Known>,
) -> Message {
    const SLOW: [Status; 2] = [from_error(Error::TimedOut), from_error(Error::ShouldWait)];
    let rows = match rows {
        Ok(rows) => rows,
        Err(why) => {
            let why = match why {
                UNAVAILABLE => ReadError::NotNow,
                why if SLOW.contains(&why) => ReadError::NotNow,
                ACCESS_DENIED => ReadError::Denied,
                // Such as a `windowd` that has ended.
                _ => ReadError::NoAnswer,
            };
            return Message::ReadFailed(serial, why);
        }
    };
    let row = |row: Row| {
        // A program that a shell has started opened its window without `appd`.
        let known = known(row.launch).unwrap_or_else(|| Known {
            app: "a program in a terminal".into(),
            describes: false,
            generation: 0,
        });
        WindowRow {
            window: row.launch,
            title: row.title,
            app: known.app,
            minimized: row.minimized,
            here: row.here,
            describes: known.describes,
            generation: known.generation,
        }
    };
    Message::WindowRows(serial, rows.into_iter().map(row).collect())
}

/// The window that is asked about.
struct Window {
    /// The app, if it has said that it answers such a question.
    owner: Option<Peer>,
    surface: Surface,
}
/// What is read now, if anything is.
///
/// `front` is asked at the last moment before an app is asked and before each part goes out. It gives
/// the time if the reader is still in front and nothing is locked. It may wait, so the time is a new
/// one.
#[derive(Default)]
pub struct Reads {
    read: Option<Read>,
    points: pointing::Pointing,
    /// The number of the last question to an app. The reader's own numbers do not go to an app: a late
    /// answer to an old question could then pass for one to a new question with the same number.
    asked: u64,
    /// When apps were asked, the oldest first.
    starts: VecDeque<u64>,
    /// The apps that have said that they answer.
    describe: Vec<Peer>,
    /// The apps that have said that they search their tables.
    find: Vec<Peer>,
    /// The questions without an answer, by app and number. See `OWED`.
    owe: Vec<(Peer, u64)>,
}
struct Read {
    reader: Peer,
    /// The reader's own number.
    serial: u64,
    owner: Peer,
    surface: Surface,
    request: Request,
    /// What survived checking and repacking the description for this reader.
    offer: Offer,
    step: Step,
    until: u64,
}
/// A keyed search names the same surface and repeats the original query
/// even while fetching an already checked reply. Ordinary Seek still counts
/// its query only on the first part.
#[derive(PartialEq, Eq)]
enum Request {
    Description { points: bool },
    Search(Query),
    Keyed(Surface, Query),
}
impl Request {
    fn search(&self) -> bool {
        !matches!(self, Self::Description { .. })
    }
    fn question(&self, asked: u64, window: u64, part: u16) -> Message {
        match self {
            Self::Description { .. } => Message::Describe(asked, window, part),
            Self::Search(q) => Message::Find(asked, window, part, q.clone()),
            Self::Keyed(surface, q) => Message::FindWithKeys(asked, *surface, part, q.clone()),
        }
    }
    fn continues(&self, original: &Self) -> bool {
        match (self, original) {
            (Self::Search(_), Self::Search(_)) => true,
            (Self::Description { points: true }, Self::Description { .. }) => true,
            _ => self == original,
        }
    }
}
enum Step {
    /// The app was asked for this part, under this number.
    Asked { asked: u64, part: u16, set: Set },
    /// The parts that the reader has not fetched yet. The first of them is this one.
    Checked {
        part: u16,
        parts: std::vec::IntoIter<Vec<u8>>,
    },
}
/// The parts of the app so far.
enum Set {
    Description(Box<Assembler>),
    Answer(find::Assembler),
    Keyed(Box<find::KeyedAssembler>),
}
impl Set {
    /// Takes the next part. With the last one all is checked, and written anew.
    fn push(
        &mut self,
        bytes: &[u8],
        request: &Request,
        offer: &mut Offer,
    ) -> sumi_exchange::Result<Option<Vec<Vec<u8>>>> {
        match (self, request) {
            (Self::Description(set), Request::Description { points }) => {
                let Some((snapshot, offered)) = set.push_with_offer(bytes)? else {
                    return Ok(None);
                };
                let (parts, sent) =
                    snapshot.parts_with_offer(if *points { offered } else { Offer::Plain })?;
                *offer = sent;
                Ok(Some(parts))
            }
            (Self::Answer(set), Request::Search(q)) => {
                let Some(answer) = set.push(bytes)? else {
                    return Ok(None);
                };
                // That what the app says is true only it knows.
                match &answer {
                    Ok(found) => found.answers(q)?,
                    Err(refused) => refused.answers(q)?,
                }
                find::parts(&answer).map(Some)
            }
            (Self::Keyed(set), Request::Keyed(_, q)) => {
                let Some((answer, keys)) = set.push(bytes)? else {
                    return Ok(None);
                };
                find::parts_with_keys(&answer, &keys, q).map(Some)
            }
            _ => Err(sumi_exchange::Error::Invalid),
        }
    }
}
impl Read {
    fn refused(self, why: ReadError) -> Told {
        (self.reader, Message::ReadFailed(self.serial, why))
    }
}
impl Reads {
    /// The same declaration used for the reader's window listing.
    pub fn can_describe(&self, app: Peer) -> bool {
        self.describe.contains(&app)
    }

    /// This app answers when it is asked what is in one of its windows. One that has not said so does not
    /// know the question, and it would end it.
    pub fn describes(&mut self, app: Peer) {
        if !self.describe.contains(&app) {
            self.describe.push(app)
        }
    }
    /// The same for a search in the tables of its windows.
    pub fn finds(&mut self, app: Peer) {
        if !self.find.contains(&app) {
            self.find.push(app)
        }
    }
    /// Takes what a reader asks, and what the app says that it reads. `app` and `protected` are those of
    /// [`allowed`], for the program that sent it. Returns what is to be sent now.
    pub fn message(
        &mut self,
        from: Peer,
        app: Option<&SystemApp>,
        protected: bool,
        m: &Message,
        out: &impl Outside,
    ) -> Option<Told> {
        // Check the original pair before asking for another keyed part or
        // handing data to the reader. Then check their connections after the wait.
        let check = |read: &self::Read, points: &mut pointing::Pointing| {
            if protected {
                return Err(ReadError::NotNow);
            }
            let keyed = matches!(read.request, Request::Keyed(..));
            if keyed {
                if points.keyed(read.reader, read.surface, &out.apps())? != read.owner {
                    return Err(ReadError::Gone);
                }
            } else if read.offer != Offer::Plain && !pointing::Target::of(read).live(&out.apps()) {
                return Err(ReadError::Gone);
            }
            let target =
                (keyed || read.offer != Offer::Plain).then_some((read.owner, read.surface));
            front(read.reader, target, read.until, out)
        };
        // What apps say counts from every app, and also while the screen is locked, as nothing is read
        // then.
        match m {
            Message::Point(..) | Message::Light(..) | Message::Pointed(..) => {
                return self.pointing(from, app, protected, m, out);
            }
            Message::ReadFailed(id, _) if self.points.awaiting(from, *id) => {
                return self.pointing(from, app, protected, m, out);
            }
            Message::Described(serial, bytes) => {
                return self.answered(from, (*serial, bytes, false), out.now(), check);
            }
            Message::Found(serial, bytes) => {
                return self.answered(from, (*serial, bytes, true), out.now(), check);
            }
            Message::ReadFailed(serial, why) => return self.failed(from, *serial, *why, out.now()),
            _ => {}
        }
        use Message::{Read, Seek, SeekWithKeys, Windows};
        let (Windows(serial) | Read(serial, ..) | Seek(serial, ..) | SeekWithKeys(serial, ..)) = *m
        else {
            return None;
        };
        // The right comes before all that is done for a reader.
        if let Err(why) = allowed(app, protected) {
            return Some((from, Message::ReadFailed(serial, why)));
        }
        let points = app.is_some_and(|app| app.rights.points);
        let (window, part, request) = match m {
            Read(_, window, part) => (*window, *part, Request::Description { points }),
            Seek(_, window, part, query) => (*window, *part, Request::Search(query.clone())),
            SeekWithKeys(..) if !points => {
                return Some((from, Message::ReadFailed(serial, ReadError::Denied)));
            }
            SeekWithKeys(_, surface, part, query) => (
                surface.window,
                *part,
                Request::Keyed(*surface, query.clone()),
            ),
            _ => {
                let rows = out.windows();
                let rows = if out.calm() { rows } else { Err(UNAVAILABLE) };
                let apps = out.apps();
                let known = |window| {
                    let (app, surface) = owner(&apps, window)?;
                    Some(Known {
                        app: app.name.clone().unwrap_or_default(),
                        describes: self.can_describe(app.peer),
                        generation: surface.generation,
                    })
                };
                return Some((from, list(serial, rows, known)));
            }
        };
        if part > 0 {
            let its = (serial, window, part);
            return Some(self.part(from, its, request, out.now(), check));
        }
        let answers = if request.search() {
            &self.find
        } else {
            self.points.rereading(from, window);
            &self.describe
        };
        let apps = out.apps();
        let target = if let Request::Keyed(surface, _) = &request {
            match self.points.keyed(from, *surface, &apps) {
                Ok(owner) => Some((owner, *surface)),
                Err(why) => {
                    self.read.take_if(|read| read.reader == from);
                    return Some((from, Message::ReadFailed(serial, why)));
                }
            }
        } else {
            None
        };
        let window = owner(&apps, window).map(|(app, surface)| Window {
            owner: answers.contains(&app.peer).then_some(app.peer),
            surface,
        });
        Some(
            self.begin(from, serial, window, request, out.now(), |reader| {
                front(reader, target, u64::MAX, out)
            }),
        )
    }
    /// `send` says whether the program took it. If an app takes no more messages, the reader hears that
    /// it does not answer. Nobody is ended for it here. Only a delivered click can ask the driver's
    /// sheet lease to bring a window forward.
    pub fn send(
        &mut self,
        told: Option<Told>,
        send: impl Fn(Peer, Message) -> bool,
    ) -> Option<Bring> {
        let bring = self.send_one(told, &send);
        for (peer, message) in self.points.extra.drain(..) {
            send(peer, message);
        }
        self.points.send_clears(&send);
        bring
    }
    fn send_one(
        &mut self,
        told: Option<Told>,
        send: &impl Fn(Peer, Message) -> bool,
    ) -> Option<Bring> {
        let delivery = self.points.delivery.take();
        let (to, m) = told?;
        if matches!(
            m,
            Message::Point(..) | Message::Light(..) | Message::Pointed(..)
        ) {
            return self.send_point(to, m, send);
        }
        // A refusal is already final. Losing one must not end a different
        // read that happens to be running for this reader.
        if matches!(m, Message::ReadFailed(..)) {
            send(to, m);
            return None;
        }
        let last = delivery.filter(|(serial, target, _)| {
            target.reader == to && matches!(m, Message::ReadPart(id, _) if id == *serial)
        });
        let question = match m {
            Message::Describe(serial, ..)
            | Message::Find(serial, ..)
            | Message::FindWithKeys(serial, ..) => Some((to, serial)),
            _ => None,
        };
        if send(to, m) {
            if let Some((_, target, offered)) = last {
                self.delivered(target, offered);
            }
            return None;
        }
        // It did not get this one. The older ones can wait there all the same.
        self.owe.retain(|its| Some(*its) != question);
        if let Some((reader, m)) = self.ended(to, ReadError::NoAnswer) {
            send(reader, m);
        }
        None
    }
    /// The reader asks for a new description, or what is in a table. This ends what it was
    /// reading before, whichever of the two it was. Returns the question to the app, or a refusal.
    fn begin(
        &mut self,
        reader: Peer,
        serial: u64,
        window: Option<Window>,
        mut request: Request,
        now: u64,
        front: impl FnOnce(Peer) -> Result<u64, ReadError>,
    ) -> Told {
        let refused = |why| (reader, Message::ReadFailed(serial, why));
        self.read.take_if(|read| read.reader == reader);
        // What another try does not change comes first.
        let Some(window) = window else {
            return refused(ReadError::Gone);
        };
        let Window { owner, surface } = window;
        let Some(owner) = owner else {
            return refused(ReadError::NotDescribed);
        };
        self.starts.retain(|at| now.saturating_sub(*at) < SPAN_NS);
        if self.read.is_some() || self.starts.len() >= READS {
            return refused(ReadError::Busy);
        }
        if self.owe.iter().filter(|(app, _)| *app == owner).count() >= OWED {
            return refused(ReadError::NoAnswer);
        }
        let now = match front(reader) {
            Ok(now) => now,
            Err(why) => return refused(why),
        };
        let (set, time) = match &mut request {
            Request::Description { points } => {
                *points &= owner != reader && owner.session == reader.session;
                (
                    Set::Description(Box::new(Assembler::new(surface))),
                    ANSWER_NS,
                )
            }
            Request::Search(_) => (Set::Answer(find::Assembler::new()), FIND_NS),
            Request::Keyed(_, q) => {
                let Ok(set) = find::KeyedAssembler::new(q) else {
                    return refused(ReadError::Bad);
                };
                (Set::Keyed(Box::new(set)), FIND_NS)
            }
        };
        self.starts.push_back(now);
        self.asked += 1;
        let question = request.question(self.asked, surface.window, 0);
        self.read = Some(Read {
            reader,
            serial,
            owner,
            surface,
            request,
            offer: Offer::Plain,
            step: Step::Asked {
                asked: self.asked,
                part: 0,
                set,
            },
            until: now.saturating_add(time),
        });
        self.owe.push((owner, self.asked));
        (owner, question)
    }
    /// A part from an app, `search` if of what it found. Returns the next question to it, or what goes to
    /// the reader. Nothing comes of a part that nobody waits for.
    fn answered(
        &mut self,
        from: Peer,
        (serial, bytes, search): (u64, &[u8], bool),
        now: u64,
        check: impl FnOnce(&Read, &mut pointing::Pointing) -> Result<u64, ReadError>,
    ) -> Option<Told> {
        self.settle(from, serial);
        let mut read = self.awaited(from, serial)?;
        if now >= read.until {
            return Some(read.refused(ReadError::NoAnswer));
        }
        // An answer to another kind of question.
        if read.request.search() != search {
            return Some(read.refused(ReadError::Bad));
        }
        let Step::Asked { part, set, .. } = &mut read.step else {
            return None;
        };
        let parts = match set.push(bytes, &read.request, &mut read.offer) {
            Ok(Some(parts)) => parts,
            Ok(None) => {
                *part += 1;
                let next = read.request.question(serial, read.surface.window, *part);
                let until = if search && *part == 1 {
                    now.saturating_add(ANSWER_NS)
                } else {
                    read.until
                };
                if matches!(read.request, Request::Keyed(..)) {
                    read.until = read.until.min(until);
                    match check(&read, &mut self.points) {
                        Err(why) => return Some(read.refused(why)),
                        Ok(now) if now >= read.until => {
                            return Some(read.refused(ReadError::NoAnswer));
                        }
                        _ => {}
                    }
                }
                read.until = until;
                self.read = Some(read);
                self.owe.push((from, serial));
                return Some((from, next));
            }
            Err(_) => return Some(read.refused(ReadError::Bad)),
        };
        read.step = Step::Checked {
            part: 0,
            parts: parts.into_iter(),
        };
        // The fetch budget starts when the last part arrives, before the
        // first check. That check must also fit in the app's answer time.
        let fetch_until = now.saturating_add(FETCH_NS);
        read.until = read.until.min(fetch_until);
        Some(self.hand_out(read, fetch_until, check))
    }
    /// The app says why it does not describe the window, or does not search it.
    fn failed(&mut self, from: Peer, serial: u64, why: ReadError, now: u64) -> Option<Told> {
        use ReadError::*;
        self.settle(from, serial);
        let read = self.awaited(from, serial)?;
        // A late refusal must have the same effect as the timer firing first.
        if now >= read.until {
            return Some(read.refused(NoAnswer));
        }
        Some(read.refused(match why {
            Gone | NotDescribed | NotNow => why,
            // An app has no say in the others. "Denied" would be about the reader.
            Denied | NoAnswer | Bad | Busy => NoAnswer,
        }))
    }
    /// An app takes its questions in order. So with this answer nothing is left of the older ones in its
    /// channel. An answer to one of them can still come if that was a search, and goes to nobody.
    fn settle(&mut self, from: Peer, serial: u64) {
        self.owe.retain(|(app, its)| *app != from || *its > serial);
    }
    /// Takes the read out if this app was asked for it under this number.
    fn awaited(&mut self, from: Peer, serial: u64) -> Option<Read> {
        self.read.take_if(|read| {
            read.owner == from && matches!(read.step, Step::Asked { asked, .. } if asked == serial)
        })
    }
    /// The reader fetches one of the later parts of what it began to read. They go in their order, and
    /// each once.
    fn part(
        &mut self,
        reader: Peer,
        (serial, window, part): (u64, u64, u16),
        request: Request,
        now: u64,
        check: impl FnOnce(&Read, &mut pointing::Pointing) -> Result<u64, ReadError>,
    ) -> Told {
        let refused = |why| (reader, Message::ReadFailed(serial, why));
        let read = match self.read.take_if(|read| read.reader == reader) {
            Some(read) => read,
            None if self.read.is_some() => return refused(ReadError::Busy),
            None => return refused(ReadError::NoAnswer),
        };
        let next = matches!(read.step, Step::Checked { part: next, .. } if next == part);
        let its = (read.serial, read.surface.window);
        if !next
            || its != (serial, window)
            || !request.continues(&read.request)
            || now >= read.until
        {
            return refused(ReadError::NoAnswer);
        }
        let fetch_until = read.until;
        self.hand_out(read, fetch_until, check)
    }
    /// The next part goes to the reader, if that is in front. The last one ends the read.
    fn hand_out(
        &mut self,
        mut read: Read,
        fetch_until: u64,
        check: impl FnOnce(&Read, &mut pointing::Pointing) -> Result<u64, ReadError>,
    ) -> Told {
        let now = match check(&read, &mut self.points) {
            Ok(now) => now,
            Err(why) => return read.refused(why),
        };
        let Step::Checked { part, parts } = &mut read.step else {
            return read.refused(ReadError::NoAnswer);
        };
        // The foreground check may have used the last of the answer or fetch time.
        if now >= read.until {
            return read.refused(ReadError::NoAnswer);
        }
        read.until = fetch_until;
        let Some(bytes) = parts.next() else {
            return read.refused(ReadError::NoAnswer);
        };
        *part += 1;
        let m = if read.request.search() {
            Message::SeekPart(read.serial, bytes)
        } else {
            Message::ReadPart(read.serial, bytes)
        };
        let told = (read.reader, m);
        if parts.len() > 0 {
            self.read = Some(read)
        } else if !read.request.search() {
            self.points.delivery = Some((read.serial, pointing::Target::of(&read), read.offer));
        }
        told
    }
    /// Call [`expire`](Self::expire) then, also if nothing else happens.
    pub fn deadline(&self) -> u64 {
        self.read
            .as_ref()
            .map_or(u64::MAX, |read| read.until)
            .min(self.points.deadline())
    }
    pub fn expire(&mut self, now: u64) -> Option<Told> {
        if self.points.tick(now) {
            self.cancel_point(ReadError::NoAnswer);
        }
        let read = self.read.take_if(|read| now >= read.until)?;
        Some(read.refused(ReadError::NoAnswer))
    }
    /// This program is gone, or its channel is. Only the reader can still be told why.
    pub fn left(&mut self, who: Peer, why: ReadError) -> Option<Told> {
        self.forget_points(Some(who), why);
        self.describe.retain(|app| *app != who);
        self.find.retain(|app| *app != who);
        self.owe.retain(|(app, _)| *app != who);
        self.ended(who, why)
    }
    /// Nothing more comes from one of the two.
    fn ended(&mut self, who: Peer, why: ReadError) -> Option<Told> {
        let read = self
            .read
            .take_if(|read| [read.reader, read.owner].contains(&who))?;
        (read.reader != who).then(|| read.refused(why))
    }
    /// The screen is locked, or the session ends. What was read is forgotten.
    pub fn lock(&mut self) -> Option<Told> {
        self.forget_points(None, ReadError::NotNow);
        Some(self.read.take()?.refused(ReadError::NotNow))
    }
}
#[cfg(test)]
mod tests;
