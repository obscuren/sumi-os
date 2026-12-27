//! The draft and any buttons that could send it are absent throughout.
//! Personal files and app recipes are private even in the description of this window.
use super::{
    BACK, EDGE, ESCAPE, PARTS, RETURN, SKILLS, SPACE, Size, TO_READ, button, escapes, paragraph,
    scroll,
};
use crate::Window;
use crate::window::personal::{AppRows, Entries, Page};
use kami::prelude::*;
use sumi_ai::{PersonalSkill, Skills};

pub(crate) const REFRESH: u64 = PARTS + 20;
pub(crate) const CARD: u64 = PARTS + 21;
pub(crate) const FILE: u64 = PARTS + 22;
pub(crate) const NEXT: u64 = PARTS + 23;
pub(crate) const TURN_ON: u64 = PARTS + 24;
pub(crate) const TURN_OFF: u64 = PARTS + 25;
/// Up to 24 consecutive keys.
pub(crate) const REVIEW: u64 = PARTS + 30;

pub(super) fn page(window: &Window, env: &kami::Environment) -> View {
    let (width, height) = window.size();
    let size = Size {
        text: env.theme.ui_size.into(),
        mono: env.theme.mono_size.into(),
        gap: env.theme.spacing.into(),
        width: width.saturating_sub(2 * u32::from(EDGE)),
    };
    window.laid_out([width, height, size.text, size.mono, size.gap]);
    let back = button("Back", BACK, window, Window::skills_back);
    let loaded = window.skills_page();
    let (inside, padding) = match &loaded {
        Page::Review(skill, offset) => {
            let room = height.saturating_sub(2 * u32::from(EDGE));
            (
                review(window, size, room, back, skill, *offset).private(),
                EDGE,
            )
        }
        _ => {
            let padding = if window.is_panel() { 16 } else { EDGE };
            let edges = 2 * u32::from(padding);
            let size = Size {
                width: width.saturating_sub(edges),
                ..size
            };
            (
                list(window, back, loaded, size, height.saturating_sub(edges)),
                padding,
            )
        }
    };
    let page = inside.padding(padding);
    let page = if window.is_panel() {
        Column::new(page).ground(Ground::Sheet)
    } else {
        page
    };
    Dialog::new(page).label("Skills")
}

fn list(window: &Window, back: View, page: Page, size: Size, room: u32) -> View {
    let recipes = window.skills();
    let enabled = window.face().skills_enabled;
    let (files, note) = match &page {
        Page::List(files, message) => (Some(files.as_ref()), *message),
        Page::Checking(_) => (None, "Checking the file again…"),
        _ => (None, "Looking for personal skills…"),
    };
    let mut title = vec![Text::new("Skills").strong(), Text::new("").grow(1)];
    if files.is_some() {
        title.push(button("Refresh", REFRESH, window, Window::show_skills));
    }
    let personal = files.is_some_and(|files| !files.is_empty());
    title.push(back.autofocus(personal));
    let mut page = vec![Row::new(title).grow(0)];
    let mut list = Vec::new();
    if !note.is_empty() && files.is_some() {
        list.push(paragraph(note, window));
    }
    if let Some(files) = files {
        let (reviews, fit) = rows(window, files, size);
        // A scroll bar adds a Tab stop before its contents. Keep short
        // personal lists beside the header so the later app reply cannot
        // get between Back and Review. Leave two rows for scrolling.
        if note.is_empty() && fit && size.button_rows(reviews.len() as u32 + 3) <= room {
            page.extend(reviews);
        } else {
            list.extend(reviews);
        }
    }
    let system = recipes
        .iter()
        .filter(|(name, _)| !recipes.is_personal(name));
    let mut system = system.peekable();
    let help = if system.peek().is_none() {
        "No Sumi skills are available."
    } else if enabled {
        "The model can read up to two recipes per question."
    } else {
        "Skills need a model with tools."
    };
    list.push(paragraph(help, window).dim());
    let state = if enabled { "On" } else { "Off" };
    for (name, summary) in system {
        let heading = format!("{name}  ·  Sumi  ·  {state}");
        list.push(paragraph(heading, window).strong());
        list.push(paragraph(summary, window));
    }
    if let Some(apps) = window.app_rows()
        && (!apps.entries.is_empty() || apps.incomplete)
    {
        let room = Skills::MAX - recipes.iter().count();
        list.push(app_rows(window, &apps, room).private());
    }
    if files.is_none() {
        list.push(paragraph(note, window).dim());
    }
    page.push(scroll(Column::new(list).grow(0), SKILLS, window).autofocus(!personal));
    Column::new(page)
}

fn app_rows(window: &Window, apps: &AppRows, room: usize) -> View {
    let tools = window.face().skills_enabled;
    let mut rows = Vec::new();
    if !apps.entries.is_empty() {
        let help =
            "An app skill marked On is available only after the model looks into that window.";
        rows.push(paragraph(help, window).dim());
    }
    for (i, (name, app)) in apps.entries.iter().enumerate() {
        // The status has its own column. An app cannot close the quotes
        // around its name, insert a line break or supply a button.
        let state = if tools && i < room {
            "App  ·  On"
        } else {
            "App  ·  Off"
        };
        let app = app.replace(['“', '”'], "�");
        let source = paragraph(format!("“{name}” from “{app}”"), window);
        rows.push(Row::new((Text::new(state).strong(), source)).grow(0));
    }
    if apps.entries.len() > room {
        let limit = format!(
            "Up to {} skills fit. Sumi and approved personal skills come first. \
             App states assume the windows are read in this order.",
            Skills::MAX
        );
        rows.push(paragraph(limit, window).dim());
    }
    if apps.incomplete {
        rows.push(paragraph("Some windows or app skills could not be listed.", window).dim());
    }
    Column::new(rows).grow(0)
}

fn rows(window: &Window, files: &Entries, size: Size) -> (Vec<View>, bool) {
    let skills = window.skills();
    let version = window.version();
    let tools = window.face().skills_enabled;
    let mut rows = Vec::new();
    let mut fit = true;
    for (i, (name, skill)) in files.iter().enumerate() {
        let approved = skills.is_personal(name);
        let state = match (approved, tools) {
            (true, true) => "On",
            (true, false) => "Off here · Approved for models with tools",
            _ => "Off",
        };
        let heading = format!("{name}  ·  Personal  ·  {state}");
        fit &= size.button("Review") + size.of(&heading) <= size.width;
        let mut row = vec![paragraph(heading, window).strong()];
        if skill.is_none() {
            fit = false;
            row.push(paragraph("Invalid or unreadable file", window).dim());
        } else if !approved && !skills.can_enable(name) {
            fit = false;
            row.push(paragraph("Name already in use or list full", window).dim());
        } else {
            let name = name.clone();
            let review = button("Review", REVIEW + i as u64, window, move |it| {
                it.review(version, &name)
            });
            row.insert(0, review.only_as_shown(version));
        }
        rows.push(Row::new(row).grow(0).private());
    }
    (rows, fit)
}

/// Each line break that belongs to the file has a visible \n, including
/// the last one. Other line breaks just wrap the display. Never break an
/// escape or leave a space at an edge where it could disappear.
fn preview(text: &str, width: usize, rows: usize) -> (String, usize) {
    let mut shown = String::new();
    let mut part = String::new();
    let (mut row, mut used, mut end) = (1, 0, 0);
    for (at, c) in text.char_indices() {
        part.clear();
        match c {
            '\n' => part.push_str("\\n"),
            '\\' => part.push_str("\\\\"),
            ' ' if used == 0
                || used + 11 > width
                || text[at + 1..].is_empty()
                || text[at + 1..].starts_with([' ', '\n']) =>
            {
                part.extend(c.escape_unicode())
            }
            ' '..='~' => part.push(c),
            _ => part.extend(c.escape_unicode()),
        }
        if used + part.len() > width {
            if row == rows {
                break;
            }
            shown.push('\n');
            row += 1;
            used = 0;
        }
        shown.push_str(&part);
        end = at + c.len_utf8();
        used += part.len();
        if c == '\n' && !text[end..].starts_with('\n') {
            used = width;
        }
    }
    (shown, end)
}

const ENABLE: &str = "Turn on starts a new conversation and resets window choices. Until you turn it off or quit, models with tools get the name and description with every question and can request the steps.";
const DISABLE: &str = "Turn off clears this conversation and resets window choices. It cannot recall information already sent.";
const ESCAPES: &str =
    r"File notation: \n for a line break, \\ for a backslash and \u{…} for a character code.";

fn review(
    window: &Window,
    size: Size,
    room: u32,
    back: View,
    skill: &PersonalSkill,
    offset: usize,
) -> View {
    let name = skill.name();
    let on = window.skills().is_personal(name);
    let face = window.face();
    let note = if on {
        DISABLE
    } else if !face.skills_enabled {
        "Choose a model with tools to turn on a skill."
    } else if !face.turns.is_empty() {
        "Choose New conversation before turning on a skill. That clears this conversation and resets window choices."
    } else {
        ENABLE
    };
    let help = format!("{note} {ESCAPES}");
    // The title shares its row with Back, Next and at most one switch.
    // Leave room for all three and the largest byte counts on any page.
    let controls = size.button("Back") + size.button("Next") + size.button("Turn off");
    let title_size = Size {
        width: size.width.saturating_sub(controls),
        ..size
    };
    let title = |start, end, len| format!("{name}  ·  Personal  ·  Bytes {start}–{end} of {len}");
    let most = Skills::FILE_MAX;
    let head = title_size
        .lines(&title(most, most, most))
        .max(size.button_rows(1));
    let high = room.saturating_sub(head + size.lines(&help));
    let lines = high / (size.mono.max(size.text) * 3).div_ceil(2);
    let columns = size.width / (size.mono * 3).div_ceil(4);
    if columns < 12 || lines == 0 || title_size.width < 80 {
        return Column::new((
            Row::new((back.autofocus(true), Text::new("").grow(1))).grow(0),
            paragraph("Make this larger to review the whole file.", window),
        ));
    }
    let file = skill.file();
    let (text, bytes) = preview(&file[offset..], columns as usize, lines as usize);
    let end = offset + bytes;
    let mut header = vec![
        paragraph(title(offset + 1, end, file.len()), window).strong(),
        back.autofocus(true),
    ];
    let version = window.version();
    let action = |name, key| {
        let [keys, clicks] = [(); 2].map(|()| window.clone());
        let press = move |it: &Window| {
            if key == TURN_OFF {
                it.turn_off(version);
            } else {
                it.read_through(version, end);
            }
        };
        Button::new(name, move || press(&clicks))
            .key_in_window(key)
            .only_as_shown(version)
            .only_with_in_view([CARD, FILE, key])
            .only_after_seeing(CARD, TO_READ)
            .only_after_seeing(FILE, TO_READ)
            .on_key(move |key, modifiers, repeat| {
                match key {
                    RETURN if !repeat && modifiers == 0 => press(&keys),
                    ESCAPE if !repeat => keys.leave(),
                    _ => {}
                }
                matches!(key, RETURN | SPACE | ESCAPE)
            })
    };
    if end < file.len() {
        header.push(action("Next", NEXT));
    } else if !on && face.turns.is_empty() && face.skills_enabled {
        header.push(action("Turn on", TURN_ON));
    }
    if on {
        header.push(action("Turn off", TURN_OFF));
    }
    let exact = Paragraph::rich(Rich {
        spans: [(0..text.len(), Style::Code)].into(),
        text: text.into(),
    });
    Column::new((
        Row::new(header).grow(0),
        paragraph(help, window),
        escapes(exact.key(FILE).only_as_shown(version), window),
    ))
    .key(CARD)
    .only_as_shown(version)
    .grow(0)
}
