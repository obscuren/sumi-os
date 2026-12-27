//! Texts of any length, in lines as wide as their place.
use super::{
    rich::{Item, Parts, Spans, TextMark},
    texts::{Look, Style},
    *,
};
use std::{borrow::Cow, ops::RangeInclusive};
use sumi_exchange::semantics::VALUE;
use sumi_gfx::text::{self, Face, Line, MAX_LINE, Mixed, OPEN_LINES, Set};
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

/// How many bytes of a text are shown. An answer of the assistant can be as long.
pub(super) const LIMIT: usize = 256 * 1024;
/// A label up to this length is told whole as soon as any of it is in view.
const SHORT: usize = 256;
/// What is drawn before an item of a list that has no number.
pub(super) const SIGN: &str = "- ";
/// How far the code of a block is from the side of its ground, in points.
pub(super) const INSIDE: u32 = 4;

/// A line of a paragraph.
#[derive(Clone)]
struct Row {
    bytes: Range<usize>,
    /// The marks whose numbers stand in it. If there are more at one place than a line has room for, the next
    /// line starts at the same byte.
    marks: Range<usize>,
    /// How far from the side it starts, in pixels of the screen.
    indent: u32,
}
/// The lines of one text in one width.
#[derive(Clone)]
pub(super) struct Flow {
    text: Rc<str>,
    spans: Option<Spans>,
    parts: Parts,
    pub(super) look: Look,
    /// How wide the sign of an item is.
    sign: u32,
    /// How much room the number of each mark takes, in points.
    numbers: Vec<u32>,
    scale: u32,
    /// Where the text is cut, if it is too long to be shown. A line `…` stands for the rest.
    cut: Option<usize>,
    /// In pixels of the screen.
    pub(super) width: u32,
    lines: Vec<Row>,
}
impl Flow {
    /// `before` has the lines of the text that this window had until now, in the same width and look.
    /// `number_room` gives how much room a number takes, in points. Returns how many lines were wrapped, too.
    pub(super) fn new(
        (text, spans): (Rc<str>, Option<Spans>),
        width: u32,
        (style, look): (Style, Look),
        before: Option<Rc<Flow>>,
        mut number_room: impl FnMut(u16) -> u32,
    ) -> (Self, usize) {
        let cut = cut(&text);
        let end = cut.unwrap_or(text.len());
        let parts = spans.as_deref().map(|spans| Parts::new(&text, end, spans));
        let parts = parts.unwrap_or_default();
        // An answer comes in pieces. What stands above its end stays as it is.
        let (mut lines, open) = before.map_or((Vec::new(), 0), |old| {
            let open = old.unchanged(&text[..end], &parts);
            (Rc::unwrap_or_clone(old).lines, open)
        });
        let line = lines.get(open);
        let start = line.map_or((0, 0), |line| (line.bytes.start, line.marks.start));
        lines.truncate(open);
        let marks = parts.marks().iter();
        let numbers = marks.map(|mark| number_room(mark.number)).collect();
        let mut flow = Self {
            numbers,
            text,
            spans,
            parts,
            look,
            sign: 0,
            scale: style.scale.into(),
            cut,
            width,
            lines,
        };
        if look == Look::default() {
            let start = start.0;
            let more = wrap(&flow.text[start..end], width, style).into_iter();
            flow.lines.extend(more.map(|line| Row {
                bytes: line.start + start..line.end + start,
                marks: 0..0,
                indent: 0,
            }))
        // `measure` has refused a size that cannot be.
        } else if let Ok(mut mixed) = style.mixed(look) {
            flow.wrap_mixed(start, &mut mixed)
        }
        let new = flow.lines.len() - open;
        (flow, new)
    }
    /// How many of the lines from the first one on are the same in this text, which comes in the place of
    /// the old one.
    fn unchanged(&self, text: &str, parts: &Parts) -> usize {
        let old = &self.text[..self.end()];
        let same = if text.starts_with(old) {
            old.len()
        } else {
            let both = old.bytes().zip(text.bytes());
            both.take_while(|(old, new)| old == new).count()
        };
        let same = same.min(self.parts.alike(parts));
        if same == old.len() {
            return self.before(self.lines.len()).saturating_sub(OPEN_LINES);
        }
        // As if the text had been cut there and got another end. Both ends can change the lines before
        // them, and in the old one these can be more.
        let last = self.lines.partition_point(|line| line.bytes.start <= same);
        self.before(last).saturating_sub(2 * OPEN_LINES)
    }
    /// So many lines, but of the numbers at the last place in them only the first line. What comes behind them
    /// can move them all.
    fn before(&self, lines: usize) -> usize {
        lines
            .checked_sub(1)
            .map_or(0, |last| self.first_of(last) + 1)
    }
    /// The lines from this byte and this mark on, where one of them starts.
    fn wrap_mixed(&mut self, (start, first): (usize, usize), mixed: &mut Mixed) {
        let width =
            |mixed: &mut Mixed, text: &str| mixed.layout(text, &[]).map(|line| line.width());
        self.sign = width(mixed, SIGN).unwrap_or(0).next_multiple_of(self.scale);
        let text = self.text.clone();
        let raw = &text[start..self.end()];
        let drawn = clean_lines(raw, true);
        let mut to_drawn = Places::new(raw.char_indices().zip(drawn.char_indices()), &drawn);
        let sets = self.parts.sets(start..self.end());
        let sets: Vec<_> = sets
            .map(|(at, set)| (to_drawn.find(at - start), set))
            .collect();
        let mut to_drawn = Places::new(raw.char_indices().zip(drawn.char_indices()), &drawn);
        let marks = self.parts.marks()[first..].iter();
        let rooms: Vec<_> = marks
            .zip(&self.numbers[first..])
            .map(|(mark, wide)| (to_drawn.find(mark.words.start - start), wide * self.scale))
            .collect();
        let mut to_raw = Places::new(drawn.char_indices().zip(raw.char_indices()), raw);
        // Where the words of the items start that were asked for. Two can take turns, so the last one
        // alone would be measured again for each line.
        let mut words = BTreeMap::new();
        let (mut at, mut passed) = (0, 0);
        // Behind the last line break there is a line only if a number stands in it.
        let ended = drawn.is_empty() || drawn.ends_with('\n');
        let more = rooms.last().is_some_and(|room| room.0 >= drawn.len());
        let last = ended && (more || drawn.is_empty() && self.lines.is_empty());
        for source in drawn.split_inclusive('\n').chain(last.then_some("")) {
            let line = source.strip_suffix("\r\n").or(source.strip_suffix('\n'));
            let line = line.unwrap_or(source);
            let mut from = 0;
            loop {
                let place = start + to_raw.find(at + from);
                let indent = self.indent(place, &mut words, mixed);
                let room = self.width.saturating_sub(indent);
                // There are neither control characters nor other sizes.
                let end = mixed.first_line_with_references(
                    &line[from..],
                    at + from,
                    &sets,
                    &rooms[passed..],
                    room,
                );
                let (bytes, numbers) = end.unwrap_or((line.len() - from, 0));
                from += bytes;
                let marks = first + passed..first + passed + numbers;
                passed += numbers;
                self.lines.push(Row {
                    bytes: place..start + to_raw.find(at + from),
                    marks,
                    indent,
                });
                let more = rooms.get(passed).is_some_and(|room| room.0 <= at + from);
                if from == line.len() && (!more || bytes + numbers == 0) {
                    break;
                }
            }
            at += source.len()
        }
    }
    /// How far from the side the line starts that starts at this place. The lines before it are there.
    fn indent(&self, at: usize, words: &mut BTreeMap<usize, u32>, mixed: &mut Mixed) -> u32 {
        let mut words_of = |item: usize| {
            let words = words.entry(item);
            *words.or_insert_with(|| self.words(self.parts.item(item), mixed))
        };
        let mut indent = match self.parts.item_on(at) {
            Some(item) => {
                let sign = if item.number == 0 { self.sign } else { 0 };
                item.around.map_or(0, words_of) + sign
            }
            None => self.parts.item_around(at).map_or(0, &mut words_of),
        };
        // Behind a number the first line of a block starts where the words of the item do, and so do
        // the others. The ground begins under the space between them.
        let around = self.parts.item_around(at).map(|item| self.parts.item(item));
        let numbered = around.is_some_and(|item| {
            item.number > 0 && self.parts.set(item.start + item.number) == Set::Block
        });
        if !numbered {
            indent += self.inside(at)
        }
        // In any depth there is room for words.
        indent.min(self.most_indent())
    }
    fn most_indent(&self) -> u32 {
        self.width / 2 / self.scale * self.scale
    }
    /// How far from the side the words of an item start.
    fn words(&self, item: &Item, mixed: &mut Mixed) -> u32 {
        let line = self
            .lines
            .partition_point(|line| line.bytes.start < item.line);
        let base = self.lines.get(line).map_or(0, |line| line.indent);
        let base = base.saturating_sub(self.inside(item.line));
        // A letter takes at least one pixel, and there can be more spaces than have room.
        let most = self.most_indent().min(MAX_LINE as u32 / 2);
        let end = item.start.min(item.line + most as usize) + item.number;
        let before = clean_lines(&self.text[item.line..end.max(item.line)], true);
        let wide = mixed.layout(&before, &[]).map_or(0, |line| line.width());
        (base + wide).next_multiple_of(self.scale).min(most)
    }
    /// How far a line that starts here is from the side of its ground.
    fn inside(&self, at: usize) -> u32 {
        let block = self.parts.set(at) == Set::Block;
        u32::from(block) * INSIDE * self.scale
    }
    pub(super) fn is_of(&self, text: &Rc<str>, spans: Option<&Spans>) -> bool {
        let same = match (&self.spans, spans) {
            (Some(old), Some(new)) => Rc::ptr_eq(old, new) || old == new,
            (None, None) => true,
            _ => false,
        };
        same && (Rc::ptr_eq(&self.text, text) || self.text == *text)
    }
    fn end(&self) -> usize {
        self.cut.unwrap_or(self.text.len())
    }
    pub(super) fn cut(&self) -> Option<usize> {
        self.cut
    }
    /// Which bytes of the text a line shows, without the line break behind it, and whether it is the
    /// `…` for the rest.
    pub(super) fn bytes(&self, at: usize) -> (Range<usize>, bool) {
        match self.lines.get(at) {
            Some(line) => (line.bytes.clone(), false),
            None => (self.end()..self.text.len(), self.cut.is_some()),
        }
    }
    pub(super) fn of(&self, bytes: Range<usize>) -> &str {
        &self.text[bytes]
    }
    /// The line that a place in the text is in. Between two lines that is the second one.
    pub(super) fn line_of(&self, at: usize) -> usize {
        if self.cut.is_some_and(|cut| at >= cut) {
            return self.lines.len();
        }
        let behind = self.lines.partition_point(|line| line.bytes.start <= at);
        behind.saturating_sub(1)
    }
    /// The line that has the number of this mark.
    pub(super) fn line_of_mark(&self, mark: usize) -> usize {
        self.lines.partition_point(|line| line.marks.end <= mark)
    }
    /// The first of the lines that start where this one does. All but the last of them have only numbers.
    pub(super) fn first_of(&self, line: usize) -> usize {
        let start = self.bytes(line).0.start;
        self.lines.partition_point(|line| line.bytes.start < start)
    }
    /// Whether these lines have only numbers, which stand at the end of the line before them. So that is the
    /// line that a place there is in.
    fn is_behind(&self, lines: &RangeInclusive<usize>) -> bool {
        let (place, before) = (self.bytes(*lines.end()).0, lines.start().checked_sub(1));
        place.is_empty() && before.is_some_and(|before| self.bytes(before).0.end == place.start)
    }
    /// All lines that start where this one does.
    fn at_one_place(&self, line: usize) -> RangeInclusive<usize> {
        let start = self.bytes(line).0.start;
        let end = self.lines.partition_point(|line| line.bytes.start <= start);
        self.first_of(line)..=line.max(end.saturating_sub(1))
    }
    /// The line for the keys, of those at the place where this one starts. A place in the text cannot tell them
    /// apart.
    pub(super) fn line_for_keys(&self, line: usize) -> usize {
        let lines = self.at_one_place(line);
        if self.is_behind(&lines) {
            lines.start() - 1
        } else {
            *lines.end()
        }
    }
    /// The line for the keys that is so many lines further down, or up if `by` is less than 0. It is always
    /// another one than `line`. None before the first line, and behind the last
    /// one it is as many as there are.
    pub(super) fn line_beside(&self, line: usize, by: i64) -> Option<usize> {
        let to = line as i64 + by;
        if by < 0 {
            let before = self.first_of(line).checked_sub(1)?;
            let to = usize::try_from(to).ok()?;
            return Some(self.line_for_keys(to.min(before)));
        }
        let to = self.with_numbers(line).end.max(to as usize);
        Some(if to < self.len() {
            self.line_for_keys(to)
        } else {
            self.len()
        })
    }
    /// This line for the keys with the lines of numbers before its first letter and behind its last one.
    pub(super) fn with_numbers(&self, line: usize) -> Range<usize> {
        let next = line + 1;
        let goes_on = next < self.len() && self.line_for_keys(next) == line;
        let end = if goes_on {
            self.at_one_place(next).end() + 1
        } else {
            next
        };
        self.first_of(line)..end
    }
    pub(super) fn len(&self) -> usize {
        self.lines.len() + usize::from(self.cut.is_some())
    }
    /// Whether one of these lines shows more than spaces.
    fn has_letters(&self, mut lines: Range<usize>) -> bool {
        lines.any(|at| {
            let (bytes, rest) = self.bytes(at);
            rest || !self.text[bytes].trim().is_empty() || !self.numbers_in(at).is_empty()
        })
    }
    pub(super) fn marks(&self) -> &[TextMark] {
        self.parts.marks()
    }
    /// Which of the marks have their numbers in this line.
    fn numbers_in(&self, at: usize) -> Range<usize> {
        self.lines.get(at).map_or(0..0, |line| line.marks.clone())
    }
    /// How much of a line has to stay free for these numbers, by the bytes of what is drawn.
    pub(super) fn rooms(&self, at: usize) -> Vec<(usize, u32)> {
        let start = self.bytes(at).0.start;
        let (mut before, mut drawn) = (start, 0);
        let rooms = self.numbers_in(at).map(|mark| {
            let to = self.marks()[mark].words.start;
            drawn += clean_line(&self.text[before..to], true).len();
            before = to;
            (drawn, self.numbers[mark] * self.scale)
        });
        rooms.collect()
    }
    /// The marks of which something is in this line: which one it is, how much room its number takes there,
    /// in points, and which of the bytes of the line are its words. Those with a number come last, in the order
    /// of [`rooms`](Self::rooms).
    pub(super) fn marks_in(&self, at: usize) -> Vec<(usize, Option<u32>, Range<usize>)> {
        let Some(Row { bytes, marks, .. }) = self.lines.get(at) else {
            return Vec::new();
        };
        // They lie in each other, so all that go on here are around the last one before, or are that one. A
        // line of numbers has no words.
        let last = marks.start.checked_sub(1).filter(|_| !bytes.is_empty());
        let before = last
            .into_iter()
            .flat_map(|last| std::iter::once(last).chain(self.parts.marks_around(last)));
        let mut all: Vec<_> = before
            .filter(|mark| self.marks()[*mark].words.end > bytes.start)
            .map(|mark| (mark, None))
            .collect();
        all.reverse();
        all.extend(marks.clone().map(|mark| (mark, Some(self.numbers[mark]))));
        let all = all.into_iter().map(|(mark, number)| {
            let words = &self.marks()[mark].words;
            let start = words.start.max(bytes.start);
            (mark, number, start..words.end.min(bytes.end).max(start))
        });
        all.collect()
    }
    /// A line as it is drawn, without the spaces at its end. In a block they stay.
    pub(super) fn line(&self, at: usize) -> String {
        let Some(Row { bytes, .. }) = self.lines.get(at) else {
            return "…".into();
        };
        let mixed = self.look.mixed;
        let mut drawn = clean_line(&self.text[bytes.clone()], mixed).into_owned();
        let kept = if mixed && !bytes.is_empty() {
            let sets = self.parts.sets(bytes.clone());
            let last = sets.last().filter(|(_, set)| *set != Set::Block);
            // Of the last part. It is the same in what is drawn, as nothing but its spaces matters.
            last.map_or(drawn.len(), |(start, _)| {
                let part = clean_line(&self.text[start..bytes.end], true);
                drawn.len() - part.len()
            })
        } else {
            0
        };
        // The spaces before a number at the end stay too.
        let number = self.rooms(at).last().map_or(0, |room| room.0);
        let kept = kept.max(number.min(drawn.len()));
        drawn.truncate(kept + drawn[kept..].trim_end().len());
        drawn
    }
    /// How the letters of a line are set, by the bytes of what is drawn.
    pub(super) fn sets(&self, at: usize) -> Vec<(usize, Set)> {
        let Some(Row { bytes, .. }) = self.lines.get(at) else {
            return Vec::new();
        };
        let (mut before, mut drawn) = (bytes.start, 0);
        let sets = self.parts.sets(bytes.clone()).map(|(start, set)| {
            drawn += clean_line(&self.text[before..start], true).len();
            before = start;
            (drawn, set)
        });
        sets.collect()
    }
    /// How far from the side a line starts, in points.
    pub(super) fn indent_of(&self, at: usize) -> u32 {
        self.lines.get(at).map_or(0, |line| line.indent) / self.scale
    }
    /// If the sign of an item stands in this line: the place in the text that it is before, and how far
    /// from it it starts, in points.
    pub(super) fn sign(&self, at: usize) -> Option<(usize, u32)> {
        let Range { start, end } = self.lines.get(at)?.bytes;
        let item = self.parts.item_on(start).filter(|item| item.number == 0)?;
        if self.first_of(at) < at {
            return None;
        }
        let away = (self.sign + self.inside(start)) / self.scale;
        Some((item.start.min(end), away))
    }
    /// Whether a part of this line is in a block. Code goes from left to right in every language, and at
    /// the other side the spaces before it would be of no use.
    fn has_block(&self, at: usize) -> bool {
        let line = self.lines.get(at).map(|line| line.bytes.clone());
        line.is_some_and(|line| self.parts.sets(line).any(|(_, set)| set == Set::Block))
    }
    /// The parts of a line that are in a block, from where to where. `None` stands for the side: there
    /// the block began in a line before, or goes on to the end of this one.
    pub(super) fn grounds(&self, at: usize) -> Vec<(Option<usize>, Option<usize>)> {
        let Some(Row { bytes, .. }) = self.lines.get(at) else {
            return Vec::new();
        };
        let sets: Vec<_> = self.parts.sets(bytes.clone()).collect();
        let next = |at: usize| sets.get(at + 1).map(|set| set.0);
        let blocks = sets
            .iter()
            .enumerate()
            .filter(|(_, set)| set.1 == Set::Block);
        let blocks = blocks.map(|(at, set)| ((at > 0).then_some(set.0), next(at)));
        blocks.collect()
    }
    /// The part of the text in these lines, with the line breaks between them. The first line begins
    /// with the text, and the last one ends with what is shown of it.
    fn part(&self, lines: Range<usize>) -> Range<usize> {
        let start = |at: usize| {
            self.lines
                .get(at)
                .map_or(self.end(), |line| line.bytes.start)
        };
        let end = if lines.end >= self.lines.len() {
            self.end()
        } else {
            self.lines[..lines.end]
                .last()
                .map_or(0, |line| line.bytes.end)
        };
        start(lines.start)..end
    }
}
/// Where a text over the limit is cut, which is between two letters.
pub(super) fn cut(text: &str) -> Option<usize> {
    if text.len() <= LIMIT {
        return None;
    }
    let at = text.floor_char_boundary(LIMIT);
    let mut letter = GraphemeCursor::new(at, text.len(), true);
    if letter.is_boundary(text, 0) == Ok(true) {
        return Some(at);
    }
    let start = letter.prev_boundary(text, 0).ok().flatten();
    // One that is longer than a line is cut there as well.
    Some(start.filter(|start| at - start <= MAX_LINE).unwrap_or(at))
}
/// Where the lines of a text are, with whatever is in it. Its odd characters are as wide as the `�`
/// that is drawn for them.
fn wrap(text: &str, width: u32, style: Style) -> Vec<Range<usize>> {
    let drawn = clean_lines(text, false);
    let lines = text::wrap(&drawn, Face::Ui, style.ui, style.scale, width);
    // The odd characters are gone, and `measure` has refused a size that cannot be.
    let lines = lines.unwrap_or_default();
    if matches!(drawn, Cow::Borrowed(_)) {
        return lines;
    }
    let mut back = Places::new(drawn.char_indices().zip(text.char_indices()), text);
    let lines = lines.into_iter();
    lines
        .map(|line| back.find(line.start)..back.find(line.end))
        .collect()
}
/// Moves each place that is within a letter to the end of that. The letters are those that are drawn: an accent joins the
/// `�` that is drawn for an odd character, but not the character itself.
pub(super) fn to_letter_ends(text: &str, mut places: Vec<&mut usize>) {
    if places.is_empty() {
        return;
    }
    places.sort();
    let drawn = clean_lines(text, true);
    let mut to_drawn = Places::new(text.char_indices().zip(drawn.char_indices()), &drawn);
    let mut to_raw = Places::new(drawn.char_indices().zip(text.char_indices()), text);
    let bytes = drawn.as_bytes();
    // Two of these are always two letters, so nothing before them matters.
    let is_plain = |at: usize| bytes.get(at).is_none_or(|b| b.is_ascii() && *b != b'\n');
    // Up to here all is known. A letter ends there.
    let mut known = 0;
    for place in places {
        let at = to_drawn.find(*place);
        if at > known {
            let mut near = (known + 1..=at).rev();
            known = near
                .find(|at| is_plain(at - 1) && is_plain(*at))
                .unwrap_or(known);
            let mut letters = drawn[known..].graphemes(true);
            while known < at {
                known += letters.next().map_or(1, str::len)
            }
        }
        *place = to_raw.find(known)
    }
}
/// Finds the places of one text in another. Each character of one stands for one of the other, but the
/// places differ, as a `�` can be longer. They are asked for in their order.
struct Places<I> {
    both: I,
    now: (usize, usize),
    /// How long the other text is.
    end: usize,
}
type At = (usize, char);
impl<I: Iterator<Item = (At, At)>> Places<I> {
    fn new(both: I, other: &str) -> Self {
        Self {
            both,
            now: (0, 0),
            end: other.len(),
        }
    }
    fn find(&mut self, place: usize) -> usize {
        while self.now.0 < place {
            let next = self.both.next().map(|((at, _), (other, _))| (at, other));
            self.now = next.unwrap_or((usize::MAX, self.end))
        }
        self.now.1
    }
}
/// A line as it is drawn. In a text with code a tab shows as a space.
fn clean_line(text: &str, tabs: bool) -> Cow<'_, str> {
    if tabs && text.contains('\t') {
        texts::clean(text.replace('\t', " "), usize::MAX).0
    } else {
        texts::clean(text, usize::MAX).0
    }
}
/// As [`clean_line`], but a line break stays.
fn clean_lines(text: &str, tabs: bool) -> Cow<'_, str> {
    let odd = |(at, c): (usize, char)| match c {
        '\n' => false,
        '\t' => !tabs,
        '\r' => !text[at + 1..].starts_with('\n'),
        _ => texts::is_odd(c),
    };
    let tab = |c| tabs && c == '\t';
    if !text.char_indices().any(|at| odd(at) || tab(at.1)) {
        return text.into();
    }
    let drawn = |at: (usize, char)| match at.1 {
        _ if odd(at) => '\u{fffd}',
        c if tab(c) => ' ',
        c => c,
    };
    text.char_indices().map(drawn).collect()
}
/// Which letters of a line are in view, also those that are only partly. `x` is where it starts.
/// `view` is what is on screen of its place. Both are in points. The box of a letter counts, not its
/// ink.
pub(super) fn letters_in_view(
    line: &Line,
    text: &str,
    x: i32,
    view: Rect,
    scale: u32,
) -> Range<usize> {
    let pixels = |to: i64| ((to - i64::from(x)).max(0) as u32).saturating_mul(scale);
    let from = pixels(view.x.into());
    let to = pixels(i64::from(view.x) + i64::from(view.w));
    // The letter where the view starts is behind all that end before it, and the one where it ends
    // is the first that does not end in it.
    let last = line.prefix(to.saturating_sub(1));
    // At an edge of the text that is not cut off there can be letters without width.
    let start = if from == 0 { 0 } else { line.prefix(from) };
    let end = if to >= line.width() {
        text.len()
    } else {
        edit::boundary(text, last + 1)
    };
    start..end
}
impl Node {
    /// How much of a paragraph is above what is in view of it.
    fn above_view(&self) -> u64 {
        (i64::from(self.clip.y) - i64::from(self.rect.y)) as u64
    }
    /// Where a line of a label or a paragraph starts, if it is so wide.
    pub(super) fn text_x(&self, wide: u32, rtl: bool) -> i32 {
        let r = self.rect;
        if rtl && !matches!(self.kind, Kind::Status(_)) {
            layout::place(i64::from(r.x) + i64::from(r.w.saturating_sub(wide)))
        } else {
            r.x
        }
    }
    /// Where a line of a paragraph starts, if it is so wide, and whether it begins at the right.
    pub(super) fn line_x(&self, flow: &Flow, at: usize, wide: u32, rtl: bool) -> (i32, bool) {
        let rtl = rtl && !flow.has_block(at);
        let indent = flow.indent_of(at) as i32;
        let x = self.text_x(wide, rtl) + if rtl { -indent } else { indent };
        (x, rtl)
    }
}
/// How many original bytes were included, and which ones may name a mark.
/// A cut at the side can leave gaps between lines, so in that case we
/// publish only the number as the name.
pub(crate) struct PublishedText {
    pub bytes: usize,
    pub contiguous: Range<usize>,
}
impl Tree {
    /// The lines of a paragraph that are in view. One that is only partly in view is left out, as half a
    /// line cannot be read. But if no text around it has a whole one in view, nothing would be left of
    /// what is there, so then it counts. The painter, the description and whoever looks for a line under
    /// the pointer have to go by this.
    pub(super) fn lines_in_view(&self, id: Id, flow: &Flow) -> Range<usize> {
        let n = &self.nodes[&id];
        if n.clip.w == 0 {
            return 0..0;
        }
        let whole = self.whole_lines(id, flow);
        if flow.has_letters(whole.clone()) || self.shows_whole_line(self.view_of(id)) {
            return whole;
        }
        let (down, line) = (n.above_view(), u64::from(n.line_height));
        let end = (down + u64::from(n.clip.h)).div_ceil(line);
        let end = flow.len().min(end as usize);
        end.min((down / line) as usize)..end
    }
    fn whole_lines(&self, id: Id, flow: &Flow) -> Range<usize> {
        let n = &self.nodes[&id];
        let (down, line) = (n.above_view(), u64::from(n.line_height));
        let end = (down + u64::from(n.clip.h)) / line;
        let end = flow.len().min(end as usize);
        end.min(down.div_ceil(line) as usize)..end
    }
    /// The innermost scroll area around an element, or else the window.
    fn view_of(&self, id: Id) -> Id {
        let mut at = id;
        while let Some(around) = self.nodes[&at].parent {
            at = around;
            if self.nodes[&at].kind == Kind::Scroll {
                break;
            }
        }
        at
    }
    /// Whether a line with letters is in view from top to bottom, of any paragraph in this element.
    fn shows_whole_line(&self, id: Id) -> bool {
        let n = &self.nodes[&id];
        if n.kind == Kind::Paragraph && n.clip.w != 0 {
            let flow = self.flow(id, n.rect.w);
            return flow.has_letters(self.whole_lines(id, &flow));
        }
        n.shown().iter().any(|id| self.shows_whole_line(*id))
    }
    /// The lines of a paragraph in a place that is so many points wide.
    pub(super) fn flow(&self, id: Id, width: u32) -> Rc<Flow> {
        let n = &self.nodes[&id];
        let text = n.text.clone().unwrap_or_default();
        let mut texts = self.texts.borrow_mut();
        if let Some(basis) = self.basis {
            texts.style(basis.style)
        }
        texts.flow(id, (&text, n.spans.as_ref()), n.look(), width)
    }
    /// The part of a paragraph in view: the lines that are drawn, but of those that are cut off at a
    /// side only the letters in view. That is never the side where they
    /// stand, so there are some of each. A sign stands for the missing ones, and one in front for the
    /// lines above, as what is left can say the opposite. Also returns how many bytes of the text
    /// these are, without the signs. None if no line is in view.
    pub(crate) fn paragraph_in_view(&self, id: Id) -> Option<(String, PublishedText)> {
        let n = &self.nodes[&id];
        // One that is hidden has no place, so its lines would be wrapped anew.
        if n.clip.w == 0 {
            return None;
        }
        let flow = self.flow(id, n.rect.w);
        let lines = self.lines_in_view(id, &flow);
        if lines.is_empty() {
            return None;
        }
        let text = n.text.as_deref().unwrap_or_default();
        let all = flow.part(lines.clone());
        let scale = u32::from(self.snapshot?.2);
        let mut texts = self.texts.borrow_mut();
        let (mut told, mut signs) = (String::new(), Vec::new());
        let mut sign = |told: &mut String| {
            signs.push(told.len());
            told.push('…')
        };
        if all.start > 0 {
            sign(&mut told)
        }
        // The first glyph can be forced past the edge by its number
        // even in a paragraph that has its entire width in view.
        let mut contiguous = n.clip.w == n.rect.w;
        if contiguous && !lines.clone().any(|at| !flow.numbers_in(at).is_empty()) {
            told += &text[all.clone()]
        } else {
            for at in lines.clone() {
                let drawn = flow.line(at);
                let line = texts.look_line(&flow, at).ok()?;
                let wide = line.width().div_ceil(scale);
                let (x, _) = n.line_x(&flow, at, wide, self.rtl());
                let mut seen = letters_in_view(&line, &drawn, x, n.clip, scale);
                // prefix() counts letters. If the clip ends in a reserved
                // space, the letter after it has not started yet.
                let right = (i64::from(n.clip.x) + i64::from(n.clip.w) - i64::from(x)).max(0);
                let right = (right as u32).saturating_mul(scale);
                if right == 0 {
                    seen = 0..0;
                } else {
                    for (&left, (byte, width)) in line.rooms().iter().zip(flow.rooms(at)) {
                        if right <= left + width {
                            seen.end = seen.end.min(byte);
                            break;
                        }
                    }
                }
                contiguous &= seen == (0..drawn.len());
                let start = |at| flow.part(at..at + 1).start;
                let next = if at + 1 < lines.end {
                    start(at + 1)
                } else {
                    all.end
                };
                let part = &text[start(at)..next];
                // A character is drawn for each one, but a `�` can be longer than what it stands
                // for.
                let place = |drawn: &str| {
                    let mut places = part.char_indices().map(|(i, _)| i);
                    places.nth(drawn.chars().count()).unwrap_or(part.len())
                };
                // The lines above have one already.
                if seen.start > 0 && (at > lines.start || all.start == 0) {
                    sign(&mut told)
                }
                told += &part[place(&drawn[..seen.start])..place(&drawn[..seen.end])];
                if seen.end < drawn.len() {
                    sign(&mut told)
                }
                // The spaces and the line break behind it. Without them the last word in view would
                // go on with the first of the next line.
                told += &part[place(&drawn)..];
            }
        }
        // A longer one is cut anyway, but who cuts it does not know what is a sign.
        told.truncate(told.floor_char_boundary(VALUE));
        let signs = signs.iter().filter(|at| **at < told.len()).count();
        let len = told.len() - signs * '…'.len_utf8();
        let contiguous = if contiguous {
            all.start..all.start + len
        } else {
            0..0
        };
        Some((
            told,
            PublishedText {
                bytes: len,
                contiguous,
            },
        ))
    }
    /// The part of a label that is told: all of a short one that is at least partly in view, and
    /// otherwise the letters in view. None if none of it is.
    pub(crate) fn label_in_view(&self, id: Id) -> Option<Range<usize>> {
        let n = &self.nodes[&id];
        let text = &*n.label;
        // There can be thousands out of sight.
        if n.clip.w == 0 {
            return None;
        }
        if text.len() <= SHORT {
            return Some(0..text.len());
        }
        let (basis, scale) = (self.basis?, u32::from(self.snapshot?.2));
        let mut texts = self.texts.borrow_mut();
        texts.style(basis.style);
        let line = texts.look(Face::Ui, text).ok()?;
        let (wide, high) = (line.width(), line.height());
        let (wide, high) = (wide.div_ceil(scale), high.div_ceil(scale));
        let view = layout::clip(
            n.clip,
            Rect::new(n.rect.x, edit::middle(n.rect, high), n.rect.w, high),
        );
        if view.w == 0 {
            return None;
        }
        let x = n.text_x(wide, self.rtl());
        Some(letters_in_view(&line, text, x, view, scale))
    }
}
