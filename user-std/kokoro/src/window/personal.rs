//! The personal catalogue is an untrusted snapshot. A press applies only to
//! the page that was on screen. Only a fresh read of that same file can add
//! it to the conversation, and each later model request checks again.
use super::{Cell, Rc, RefCell, Skills, State, Window};
use kami::{Background, WindowRow};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sumi_ai::{AppSkill, PersonalSkill, Stop};

/// Keep an invalid entry visible as Off, without trusting any part of its file.
pub(crate) type Entries = BTreeMap<String, Option<PersonalSkill>>;

#[derive(Clone, Default)]
pub(crate) enum Page {
    #[default]
    Closed,
    Loading(&'static str),
    List(Rc<Entries>, &'static str),
    Review(PersonalSkill, usize),
    Checking(PersonalSkill),
}

#[derive(Default)]
pub(super) struct Browser {
    pub(super) active: Cell<bool>,
    page: State<Page>,
    apps: State<Option<Rc<AppRows>>>,
    ticket: Cell<u64>,
    reading: RefCell<Option<Stop>>,
}

/// Display only. Keep neither the files nor any model-facing identifiers.
#[derive(Default, PartialEq)]
pub(crate) struct AppRows {
    pub entries: Vec<(String, String)>,
    pub incomplete: bool,
}

pub(crate) struct ReadApps {
    windows: Arc<[WindowRow]>,
    stop: Stop,
}

impl ReadApps {
    pub(crate) fn run(self, mut list: impl FnMut(u64, u64, &Stop) -> Vec<AppSkill>) -> AppRows {
        let start = Instant::now();
        let mut rows = AppRows::default();
        // Start calls for at most a second. Each list has its own one-second
        // deadline, so even the last call cannot hold up discovery indefinitely.
        for (i, row) in self.windows.iter().enumerate() {
            if self.stop.stopped()
                || start.elapsed() >= Duration::from_secs(1)
                || i == Skills::MAX
                || rows.entries.len() == Skills::MAX
            {
                rows.incomplete = true;
                break;
            }
            let files = list(row.generation, row.window, &self.stop);
            let room = Skills::MAX - rows.entries.len();
            rows.incomplete |= files.len() > room;
            let app = crate::steps::app_of(row);
            for file in files.into_iter().take(room) {
                rows.entries.push((file.name().to_owned(), app.clone()));
            }
        }
        rows
    }
}

pub(crate) struct Read {
    name: Option<String>,
    stop: Stop,
}

impl Read {
    pub(crate) fn run(
        self,
        list: impl FnOnce(&Stop) -> Option<Vec<String>>,
        read: impl Fn(&str, &Stop) -> Option<Vec<u8>>,
    ) -> Option<Entries> {
        if self.stop.stopped() {
            return None;
        }
        let names = match self.name {
            Some(name) => vec![name],
            None => list(&self.stop)?,
        };
        if names.len() > Skills::MAX {
            return None;
        }
        let mut files = Entries::new();
        for name in names {
            if self.stop.stopped() || !Skills::valid_name(&name) || files.contains_key(&name) {
                return None;
            }
            let skill = read(&name, &self.stop).and_then(|bytes| PersonalSkill::new(&name, bytes));
            files.insert(name, skill);
        }
        Some(files)
    }
}

impl Window {
    pub(crate) fn skills_page(&self) -> Page {
        self.0.personal.page.get()
    }

    pub(crate) fn skills_open(&self) -> bool {
        !matches!(self.skills_page(), Page::Closed)
    }

    fn set_page(&self, page: Page) {
        let browser = &self.0.personal;
        if let Some(stop) = browser.reading.take() {
            stop.stop();
        }
        browser.ticket.set(browser.ticket.get() + 1);
        browser.apps.set(None);
        self.0.version.update(|v| *v += 1);
        browser.page.update(|state| *state = page);
    }

    pub(crate) fn show_skills(&self) {
        if self.0.closed.get() || !self.0.personal.active.get() || self.face().runs {
            return;
        }
        self.other_key();
        self.reads();
        self.set_page(Page::Loading(""));
    }

    pub(super) fn close_skills(&self) {
        if self.skills_open() {
            self.set_page(Page::Closed);
        }
    }

    pub(crate) fn skills_back(&self) {
        match self.skills_page() {
            Page::Review(..) | Page::Checking(_) => self.show_skills(),
            _ => self.close_skills(),
        }
    }

    /// Personal files always go first. A failed app job cannot invalidate a
    /// personal approval or delay showing its Review button.
    #[must_use]
    pub fn personal_job(&self) -> Option<Background> {
        if let Some((request, complete)) = self.personal_request() {
            return Some(Background::new(
                move || request.run(crate::personal::list, crate::personal::read),
                move |result| complete(result.flatten()),
            ));
        }
        let (request, complete) = self.app_request()?;
        Some(Background::new(
            move || request.run(crate::app_skills::list),
            complete,
        ))
    }

    pub(crate) fn app_rows(&self) -> Option<Rc<AppRows>> {
        self.0.personal.apps.get()
    }

    pub(crate) fn app_request(&self) -> Option<(ReadApps, impl FnOnce(Option<AppRows>) + 'static)> {
        let browser = &self.0.personal;
        if !matches!(self.skills_page(), Page::List(..))
            || browser.reading.borrow().is_some()
            || self.app_rows().is_some()
        {
            return None;
        }
        let windows = self.0.kokoro.borrow().app_recipe_windows();
        if windows.is_empty() {
            return None;
        }
        let windows: Arc<[WindowRow]> = windows.into();
        let stop = Stop::new();
        browser.reading.replace(Some(stop.clone()));
        let request = ReadApps {
            windows: windows.clone(),
            stop,
        };
        let ticket = browser.ticket.get();
        let window = self.clone();
        Some((request, move |result: Option<AppRows>| {
            let browser = &window.0.personal;
            if browser.ticket.get() == ticket {
                browser.reading.take();
                let same = window.0.kokoro.borrow().app_recipe_windows() == windows.as_ref();
                // Change only the trailing rows. A simultaneous press on
                // Review still refers to the same personal snapshot.
                browser
                    .apps
                    .set(Some(Rc::new(result.filter(|_| same).unwrap_or_default())));
            }
        }))
    }

    pub(crate) fn personal_request(
        &self,
    ) -> Option<(Read, impl FnOnce(Option<Entries>) + 'static)> {
        let browser = &self.0.personal;
        if browser.reading.borrow().is_some() {
            return None;
        }
        let name = match self.skills_page() {
            Page::Loading(_) => None,
            Page::Checking(skill) => Some(skill.name().to_owned()),
            _ => return None,
        };
        let stop = Stop::new();
        browser.reading.replace(Some(stop.clone()));
        let ticket = browser.ticket.get();
        let window = self.clone();
        Some((Read { name, stop }, move |files| {
            if window.0.personal.ticket.get() == ticket {
                window.loaded(files);
            }
        }))
    }

    fn loaded(&self, files: Option<Entries>) {
        match self.skills_page() {
            Page::Loading(message) => {
                let mut note = if files.is_none() {
                    "Could not read personal skills. Try Refresh."
                } else {
                    message
                };
                let files = files.unwrap_or_default();
                let expired = self
                    .skills()
                    .personal()
                    .filter(|skill| {
                        files.get(skill.name()).and_then(Option::as_ref) != Some(*skill)
                    })
                    .map(|skill| skill.name().to_owned())
                    .collect::<Vec<_>>();
                if !expired.is_empty() {
                    self.call(|kokoro| {
                        for name in expired {
                            kokoro.disable_personal(&name);
                        }
                        Vec::new()
                    });
                    note = "Changed or unavailable personal skills were turned off.";
                }
                self.set_page(Page::List(Rc::new(files), note));
            }
            Page::Checking(skill) => {
                let same = files
                    .as_ref()
                    .and_then(|all| all.get(skill.name()))
                    .and_then(Option::as_ref)
                    == Some(&skill);
                if same && !self.moves() && self.face().skills_enabled && !self.face().runs {
                    self.toggle(skill, true);
                } else {
                    self.set_page(Page::Loading(
                        "Could not verify this file. It stayed off. Review it again.",
                    ));
                }
            }
            _ => {}
        }
    }

    pub(crate) fn review(&self, version: u64, name: &str) {
        if version != self.version() || self.moves() || self.face().runs {
            return;
        }
        if let Page::List(files, _) = self.skills_page()
            && let Some(Some(skill)) = files.get(name)
        {
            self.set_page(Page::Review(skill.clone(), 0));
        }
    }

    /// 'end' is the byte just after the part in view. No page number is
    /// translated to an offset after a resize, which could skip text.
    pub(crate) fn read_through(&self, version: u64, end: usize) {
        if version != self.version() || self.moves() || self.face().runs {
            return;
        }
        let Page::Review(skill, offset) = self.skills_page() else {
            return;
        };
        if end > offset && end < skill.file().len() && skill.file().is_char_boundary(end) {
            self.set_page(Page::Review(skill, end));
        } else if end == skill.file().len()
            && self.face().turns.is_empty()
            && self.face().skills_enabled
            && self.skills().can_enable(skill.name())
        {
            self.set_page(Page::Checking(skill));
        }
    }

    pub(crate) fn turn_off(&self, version: u64) {
        if version == self.version()
            && !self.moves()
            && !self.face().runs
            && let Page::Review(skill, _) = self.skills_page()
        {
            self.toggle(skill, false);
        }
    }

    fn toggle(&self, skill: PersonalSkill, enable: bool) {
        let mut changed = false;
        self.call(|kokoro| {
            changed = if enable {
                kokoro.enable_personal(skill)
            } else {
                kokoro.disable_personal(skill.name())
            };
            Vec::new()
        });
        if changed {
            self.new_conversation();
            self.set_page(Page::Loading(
                "New conversation started. Check the window labels before asking.",
            ));
        } else {
            self.set_page(Page::Loading(
                "Could not change this skill. Check the list again.",
            ));
        }
    }

    #[cfg(any(test, feature = "guest-check"))]
    pub(super) fn personal_marker(&self) -> Option<&'static str> {
        match self.skills_page() {
            Page::Review(..) => Some("Personal review"),
            Page::List(_, _) if self.skills().personal().next().is_some() => Some("Personal on"),
            Page::List(files, _) if files.values().any(Option::is_some) => {
                Some("Personal available")
            }
            Page::List(..) if self.app_rows().is_some_and(|apps| !apps.entries.is_empty()) => {
                Some("App skills available")
            }
            Page::Closed
                if self
                    .face()
                    .notice
                    .contains("A personal skill was turned off.") =>
            {
                Some("Personal expired")
            }
            _ => None,
        }
    }
}
