//! A streaming text reader. It does not follow links, request images, run scripts or lay out CSS.
//! One tag at a time, with an explicit limit on nesting. Excess input can only shorten the text.

use crate::search::Results;
use sumi_proto::web::{ANSWER_MAX, Why};

/// Attribute values are taken from the opening tag only. Skip quoted values
/// whole, so words within them are never taken for another attribute.
pub(crate) fn attr(mut s: &str, key: &str) -> Option<String> {
    while !s.is_empty() {
        s = s.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
        let stop = s
            .find(|c: char| c.is_ascii_whitespace() || matches!(c, '=' | '/'))
            .unwrap_or(s.len());
        let name = &s[..stop];
        s = s[stop..].trim_start();
        let value = if let Some(rest) = s.strip_prefix('=') {
            s = rest.trim_start();
            if let Some(q) = s.chars().next().filter(|c| matches!(c, '\'' | '"')) {
                let (v, rest) = s[1..].split_once(q)?;
                s = rest;
                v
            } else {
                let n = s.find(char::is_whitespace).unwrap_or(s.len());
                let (v, rest) = s.split_at(n);
                s = rest;
                v
            }
        } else {
            ""
        };
        if name.eq_ignore_ascii_case(key) {
            return Some(value.to_owned());
        }
    }
    None
}

fn hidden(params: &str) -> bool {
    if attr(params, "hidden").is_some()
        || attr(params, "aria-hidden").is_some_and(|s| s.eq_ignore_ascii_case("true"))
    {
        return true;
    }
    attr(params, "style").is_some_and(|css| {
        css.split(';')
            .filter_map(|s| s.split_once(':'))
            .any(|(key, value)| {
                let value = value.split('!').next().unwrap_or("").trim();
                (key.trim().eq_ignore_ascii_case("display") && value.eq_ignore_ascii_case("none"))
                    || (key.trim().eq_ignore_ascii_case("visibility")
                        && value.eq_ignore_ascii_case("hidden"))
            })
    })
}

pub(crate) fn unescape(input: &str) -> String {
    let mut out = String::new();
    let mut rest = input;
    while let Some((before, after)) = rest.split_once('&') {
        out.push_str(before);
        if let Some(end) = after.as_bytes().iter().take(32).position(|&b| b == b';')
            && let Some(c) = entity(&after[..end])
        {
            out.push(c);
            rest = &after[end + 1..];
        } else {
            out.push('&');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let n = if let Some(hex) = number.strip_prefix(['x', 'X']) {
            u32::from_str_radix(hex, 16).ok()?
        } else {
            number.parse::<u32>().ok()?
        };
        return Some(char::from_u32(n).filter(|c| *c != '\0').unwrap_or('�'));
    }
    entities::named(name)
}
mod entities;

const MAX_TAG: usize = 32 * 1024;
const MAX_DEPTH: usize = 512;

#[derive(Default)]
struct Omitted {
    pictures: u32,
    forms: u32,
    scripts: u32,
    hidden: u32,
    links: u32,
}

#[derive(Default)]
pub(crate) struct Html {
    text: String,
    space: bool,
    pre: bool,
    omitted: Omitted,
    cut: bool,
    tag: String,
    quote: Option<char>,
    comment: bool,
    tail: u8,
    entity: String,
    // Only a matching end tag ends an omitted section. The depth counts nested elements of that name.
    ignore: Option<(String, usize)>,
    raw: Option<&'static str>,
    depth: usize,
    search: Option<Results>,
}

impl Html {
    pub(crate) fn new(search: bool) -> Self {
        Self {
            search: search.then(Results::default),
            ..Self::default()
        }
    }

    pub(crate) fn put(&mut self, c: char) {
        if self.cut {
            return;
        }
        if self.comment {
            if c == '>' && self.tail >= 2 {
                self.comment = false;
                self.tail = 0;
            } else if c == '-' {
                self.tail = self.tail.saturating_add(1);
            } else {
                self.tail = 0;
            }
            return;
        }
        if let Some(raw) = self.raw {
            // In script and style bodies, only the matching end tag has meaning.
            if c == '<' {
                self.tag.clear();
                self.tag.push(c);
            } else if !self.tag.is_empty() {
                if self.tag.len() < raw.len() {
                    self.tag.push(c.to_ascii_lowercase());
                    if !raw.starts_with(&self.tag) {
                        self.tag.clear();
                    }
                } else if c == '>' {
                    self.raw = None;
                    self.tag.clear();
                } else if !c.is_ascii_whitespace() && c != '/' {
                    self.tag.clear();
                }
            }
            return;
        }
        if !self.tag.is_empty() {
            if self.tag == "<" && !c.is_ascii_alphabetic() && !matches!(c, '/' | '!' | '?') {
                self.tag.clear();
                self.emit('<');
            } else {
                if self.tag.len() + c.len_utf8() > MAX_TAG {
                    self.cut = true;
                    return;
                }
                if let Some(q) = self.quote {
                    if c == q {
                        self.quote = None;
                    }
                } else if matches!(c, '\'' | '"') {
                    self.quote = Some(c);
                } else if c == '>' {
                    let mut tag = std::mem::take(&mut self.tag);
                    self.process(&tag[1..]);
                    tag.clear();
                    self.tag = tag;
                    return;
                }
                self.tag.push(c);
                if self.tag == "<!--" {
                    self.comment = true;
                    self.tag.clear();
                }
                return;
            }
        }
        if !self.entity.is_empty() {
            if c == ';' {
                let decoded = entity(&self.entity[1..]);
                if let Some(value) = decoded {
                    self.entity.clear();
                    self.emit(value);
                    return;
                }
            } else if (c.is_ascii_alphanumeric() || c == '#') && self.entity.len() < 32 {
                self.entity.push(c);
                return;
            }
            self.flush_entity();
        }
        if c == '<' {
            self.tag.push('<');
        } else if c == '&' {
            self.entity.push('&');
        } else {
            self.emit(c);
        }
    }

    fn flush_entity(&mut self) {
        for c in std::mem::take(&mut self.entity).chars() {
            self.emit(c);
        }
    }

    fn emit(&mut self, c: char) {
        if self.ignore.is_some() || self.cut {
            return;
        }
        if let Some(results) = self.search.as_mut() {
            results.put(c);
            return;
        }
        if !self.pre && (c.is_whitespace() || c.is_control()) {
            self.space = !self.text.is_empty() && !self.text.ends_with([' ', '\n']);
            return;
        }
        if self.space {
            self.append(" ");
            self.space = false;
        }
        self.append(c.encode_utf8(&mut [0; 4]));
    }

    fn append(&mut self, s: &str) {
        if self.search.is_none() && !self.cut {
            if self.text.len() + s.len() <= ANSWER_MAX {
                self.text.push_str(s);
            } else {
                self.cut = true;
            }
        }
    }

    fn newline(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.append("\n");
        }
        self.space = false;
    }

    fn process(&mut self, tag: &str) {
        let end = tag.starts_with('/');
        let source = tag.strip_prefix('/').unwrap_or(tag);
        let at = source
            .find(|c: char| c.is_ascii_whitespace() || c == '/')
            .unwrap_or(source.len());
        if at == 0 || at > 128 || !source.as_bytes()[0].is_ascii_alphabetic() {
            return;
        }
        let name = source[..at].to_ascii_lowercase();
        let params = &source[at..];
        let name = name.as_str();
        let void = matches!(
            name,
            "area"
                | "base"
                | "br"
                | "col"
                | "embed"
                | "hr"
                | "img"
                | "input"
                | "link"
                | "meta"
                | "param"
                | "source"
                | "track"
                | "wbr"
        );
        if !end && matches!(name, "script" | "style" | "iframe") {
            if name == "script" {
                self.omitted.scripts += 1;
            } else {
                self.omitted.hidden += 1;
            }
            self.raw = Some(match name {
                "script" => "</script",
                "style" => "</style",
                _ => "</iframe",
            });
            return;
        }
        if let Some((outer, n)) = self.ignore.as_mut() {
            if name == outer {
                if !end {
                    *n += 1;
                } else if *n > 1 {
                    *n -= 1;
                } else {
                    self.ignore = None;
                }
            }
            return;
        }
        if !end
            && (matches!(name, "template" | "noscript" | "svg" | "nav")
                || hidden(params)
                || (name == "input"
                    && attr(params, "type").is_some_and(|v| v.eq_ignore_ascii_case("hidden"))))
        {
            self.omitted.hidden += 1;
            if !void && !(name == "svg" && params.ends_with('/')) {
                self.ignore = Some((name.into(), 1));
            }
            return;
        }
        if !void {
            if end {
                self.depth = self.depth.saturating_sub(1);
            } else if self.depth >= MAX_DEPTH {
                self.cut = true;
                return;
            } else {
                self.depth += 1;
            }
        }
        if let Some(results) = &mut self.search {
            if !end {
                results.tag(name, params);
            } else if name == "a" {
                results.tag("/a", "");
            }
            return;
        }
        match name {
            "p" | "title" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "section" | "article"
            | "div" | "hr" | "br" | "tr" | "blockquote" | "table" | "ul" | "ol" => self.newline(),
            "li" => {
                self.newline();
                if !end {
                    self.append("- ");
                }
            }
            "pre" => {
                self.newline();
                self.pre = !end;
            }
            "td" | "th" if !end && !self.text.is_empty() && !self.text.ends_with('\n') => {
                self.append(" | ");
                self.space = false;
            }
            "a" if !end && attr(params, "href").is_some() => self.omitted.links += 1,
            "form" if !end => self.omitted.forms += 1,
            "img" => {
                self.omitted.pictures += 1;
                if let Some(alt) = attr(params, "alt").filter(|s| !s.trim().is_empty()) {
                    for c in format!("[picture: {}]", unescape(&alt)).chars() {
                        self.emit(c);
                    }
                }
            }
            _ => {}
        }
    }

    pub(crate) fn end(mut self) -> Result<(String, bool), Why> {
        self.flush_entity();
        self.cut |=
            !self.tag.is_empty() || self.comment || self.raw.is_some() || self.ignore.is_some();
        if let Some(search) = self.search {
            let (s, cut) = search.end()?;
            return Ok((s, cut || self.cut));
        }
        self.text.truncate(self.text.trim_end().len());
        let o = self.omitted;
        if o.scripts + o.pictures + o.links + o.forms + o.hidden != 0 {
            let mut note = format!(
                "Left out: {} pictures, {} forms, {} scripts, {} hidden sections, {} link addresses.",
                o.pictures, o.forms, o.scripts, o.hidden, o.links
            );
            if o.scripts > 0 {
                note.push_str(" Content built by scripts may be missing.");
            }
            if self.text.len() + note.len() + 1 > ANSWER_MAX {
                self.cut = true;
                self.text
                    .truncate(self.text.floor_char_boundary(ANSWER_MAX - note.len() - 1));
            }
            if o.scripts > 0 && self.text.chars().take(200).count() < 200 {
                self.text.insert_str(0, &format!("{note}\n"));
            } else {
                self.text.push('\n');
                self.text.push_str(&note);
            }
        }
        Ok((self.text, self.cut))
    }
}
