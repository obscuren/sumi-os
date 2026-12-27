//! Permission to use the web belongs to one conversation. Once any private
//! information was given to a model even a new model needs a press per request.

use std::rc::Rc;

use kami::{
    keys::{ESCAPE, RETURN, SPACE},
    prelude::*,
};
use sumi_ai::{NAME, Pages, assistant_name};
use sumi_proto::web::{Ask, SEARCH_HOST, fetch_host};

use crate::view::{PARTS, Size, TO_READ, button, escapes, paragraph};
use crate::{Kokoro, Ticket, Window};

pub(crate) const WEB_SLIP: u64 = PARTS + 15;
pub(crate) const SEND: u64 = PARTS + 16;
pub(crate) const DECLINE: u64 = PARTS + 17;
pub(crate) const NEXT: u64 = PARTS + 18;
const PADDING: u16 = 8;

#[derive(Default)]
pub(crate) struct Online {
    pub allowed: bool,
    saw_windows: bool,
    personal_skills: bool,
    apps: Vec<String>,
    /// A page stays only until another is requested, or New conversation.
    pub pages: Pages,
    pub slip: Option<Rc<WebSlip>>,
    /// A site can influence a later file offer even through an error such as a redirect.
    last: Option<Site>,
    /// A later search can be followed by reading more of this page from memory.
    /// Keep its host for file offers even if a failed fetch clears the page.
    last_page: Option<String>,
    several: bool,
}

struct Site {
    host: String,
    /// The service returned a page or search result. Otherwise it may not even have connected.
    read: bool,
}

impl Online {
    /// The catalogue alone sends personal file contents, even if the
    /// model never asks to read the instructions.
    pub fn personal_skills(&mut self) {
        self.allowed = false;
        self.personal_skills = true;
    }

    pub fn private(&mut self, app: Option<&String>) {
        self.allowed = false;
        self.saw_windows = true;
        if let Some(app) = app
            && !self.apps.contains(app)
        {
            self.apps.push(app.clone());
        }
    }

    /// Record the attempt at dispatch. Stop can end it without a reply.
    pub fn tried(&mut self, host: &str) {
        self.several |= self.last.as_ref().is_some_and(|last| last.host != host);
        self.last = Some(Site {
            host: host.into(),
            read: false,
        });
    }

    pub fn read(&mut self, what: &Ask) {
        if let Some(site) = &mut self.last {
            site.read = true;
            if matches!(what, Ask::Page { .. }) {
                self.last_page = Some(site.host.clone());
            }
        }
    }

    pub fn warning(&self) -> Option<String> {
        let site = self.last.as_ref()?;
        let verb = if site.read { "used" } else { "tried to reach" };
        let mut warning = format!("This conversation {verb} {}.", site.host);
        match self.last_page.as_deref() {
            Some(host) if host != site.host => {
                warning.push_str(&format!(" It also read a page from {host}."));
            }
            _ if self.several => warning.push_str(" It also tried other sites."),
            _ => {}
        }
        warning.push_str(" Check that you asked for this file.");
        Some(warning)
    }

    // The chosen name comes from a personal file and goes in every question's
    // instructions, even the first one after New conversation.
    fn is_private(&self) -> bool {
        self.saw_windows || self.personal_skills || assistant_name() != NAME
    }

    pub fn review(&mut self, ticket: Ticket, what: &Ask, question: &str) -> bool {
        if self.allowed && !self.is_private() {
            return false;
        }
        let (who, gets) = destination(what);
        let page = matches!(what, Ask::Page { .. });
        let private = self.is_private().then(|| match self.apps.as_slice() {
            [] if !self.saw_windows && self.personal_skills => {
                "The model knows about your personal skills.".into()
            }
            [] if !self.saw_windows => {
                "The model knows the name you chose for your assistant.".into()
            }
            [] => "This conversation knows which windows are open.".into(),
            [app] => format!("This conversation has looked into {app}."),
            [app, rest @ ..] => format!(
                "This conversation has looked into {app} and {} more.",
                rest.len()
            ),
        });
        self.slip = Some(Rc::new(WebSlip {
            ticket,
            who: who.into(),
            gets: gets.into(),
            page,
            private,
            generated: page && !question.split_whitespace().any(|word| word == gets),
            what: what.clone(),
            parts: preview(gets),
            offset: 0,
        }));
        true
    }

    /// Taking the slip consumes the ticket even when a click arrives twice.
    pub fn take(&mut self, ticket: Ticket, approved: bool) -> Option<Ask> {
        let slip = self.slip.take_if(|slip| slip.ticket == ticket)?;
        self.allowed = approved && !self.is_private();
        Some(slip.what.clone())
    }
}

/// The request being offered to the person. The recipient and the exact
/// URL or query come from the request that will be sent.
#[derive(Clone, PartialEq, Eq)]
pub struct WebSlip {
    pub ticket: Ticket,
    pub who: String,
    pub gets: String,
    what: Ask,
    page: bool,
    pub(crate) private: Option<String>,
    generated: bool,
    parts: Vec<String>,
    pub(crate) offset: usize,
}

impl Kokoro {
    /// Nothing goes to the web until this request is approved.
    #[must_use]
    pub fn web_slip(&self) -> Option<&WebSlip> {
        self.online.slip.as_deref()
    }

    /// Require approval again starting with the next request.
    pub fn web_off(&mut self) {
        self.online.allowed = false;
    }
}

pub(crate) fn destination(what: &Ask) -> (&str, &str) {
    match what {
        Ask::Lookup { words } => (SEARCH_HOST, words),
        Ask::Page { address } => (fetch_host(address).unwrap_or_default(), address),
    }
}

/// Show the bytes unambiguously, including invisible letters, bidi controls
/// and a literal backslash before what would otherwise look like an escape.
fn preview(text: &str) -> Vec<String> {
    const LIMIT: usize = 144;
    let mut parts = Vec::new();
    let mut part = String::new();
    for (i, c) in text.char_indices() {
        let shown = match c {
            '\\' => "\\\\".into(),
            // Never leave white space at a boundary between parts. Even the
            // longest escape for the next letter fits in ten bytes.
            ' ' if part.is_empty()
                || part.len() + 11 > LIMIT
                || text[i + 1..].is_empty()
                || text[i + 1..].starts_with(' ') =>
            {
                "\\u{20}".into()
            }
            ' '..='~' => c.to_string(),
            _ => c.escape_unicode().to_string(),
        };
        // Keep each part short enough to see in one go, with whole escapes.
        if part.len() + shown.len() > LIMIT {
            parts.push(std::mem::take(&mut part));
        }
        part.push_str(&shown);
    }
    parts.push(part);
    parts
}

impl WebSlip {
    pub(crate) fn shown(&self) -> &str {
        &self.parts[self.offset]
    }

    fn title(&self) -> String {
        let ask = if self.page {
            "Fetch a page from"
        } else {
            "Send a search to"
        };
        let page = if self.parts.len() > 1 {
            format!(" (part {} of {})", self.offset + 1, self.parts.len())
        } else {
            String::new()
        };
        format!("{ask} {}?{page}", self.who)
    }

    fn warning(&self) -> String {
        let origin = if self.generated {
            "The model chose this address. "
        } else {
            ""
        };
        let how = match &self.private {
            Some(who) => format!("{who} Check for private details. Send allows only this request."),
            None => format!(
                "{} may send more requests to other sites without asking until Web ×, New conversation or a window read.",
                assistant_name()
            ),
        };
        format!("{origin}Sites see your internet address. {how}")
    }

    pub(crate) fn high(&self, size: Size) -> u32 {
        let size = Size {
            width: size.width.saturating_sub(2 * u32::from(PADDING)),
            ..size
        };
        let lines = self
            .parts
            .iter()
            .map(|s| size.lines(s))
            .max()
            .unwrap_or_default();
        size.lines(&self.title())
            + lines
            + size.lines(&self.warning())
            + size.button_rows(1)
            + 2 * u32::from(PADDING)
    }

    pub(crate) fn card(&self, window: &Window, size: Size, room: u32) -> View {
        let mut all = vec![paragraph(self.title(), window)];
        if self.high(size) > room {
            all.push(
                paragraph(
                    "Make the window taller to see all of this before sending.",
                    window,
                )
                .dim(),
            );
        }
        let text = self.shown();
        all.push(escapes(
            Paragraph::rich(Rich {
                text: text.into(),
                spans: [(0..text.len(), Style::Code)].into(),
            }),
            window,
        ));
        all.push(paragraph(self.warning(), window));
        let (ticket, offset) = (self.ticket, self.offset);
        let next = (offset + 1 < self.parts.len()).then_some(offset + 1);
        let (name, key) = if next.is_some() {
            ("Next", NEXT)
        } else {
            ("Send", SEND)
        };
        let [keys, clicks] = [(); 2].map(|()| window.clone());
        let send = Button::new(name, move || clicks.approve(ticket, offset, next))
            .key_in_window(key)
            .only_as_shown(window.version())
            .only_with_in_view([WEB_SLIP])
            .only_after_seeing(WEB_SLIP, TO_READ)
            .on_key(move |key, modifiers, repeat| {
                match key {
                    RETURN if !repeat && modifiers == 0 => keys.approve(ticket, offset, next),
                    SPACE if !repeat => keys.hint(),
                    ESCAPE if !repeat => keys.leave(),
                    _ => {}
                }
                matches!(key, RETURN | SPACE | ESCAPE)
            });
        let dont = button("Don't", DECLINE, window, move |it| it.decline(ticket));
        let hint = if window.hints() {
            if next.is_some() {
                "Press Return or click for more."
            } else {
                "Press Return or click to send."
            }
        } else {
            ""
        };
        all.push(Row::new((send, dont, Text::new(hint).grow(1))).grow(0));
        let card = Column::new(all)
            .padding(PADDING)
            .least(size.width, 0)
            .grow(0);
        let card = Column::new(card)
            .ground(Ground::Well)
            .grow(0)
            .key(WEB_SLIP)
            .only_as_shown(window.slip_version(ticket) + window.version());
        Row::new((card, Text::new("").grow(1))).grow(0)
    }
}

pub(crate) fn visible(text: &str) -> String {
    preview(text).concat()
}
