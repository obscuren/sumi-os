//! The numbered marks in the text of a paragraph, as things to press.
//!
//! Where a mark is comes from the lines that are drawn, for the painter, the pointer and the description alike:
//! its number, and its words in each line that has some of them.
use super::{
    flow::Flow,
    selecting::{SeenLine, SeenText},
    *,
};
use sumi_gfx::{Canvas, Color, text::Text};

/// Logical pixels below the letters of a paragraph with references.
pub(super) const UNDER: u32 = 2;

impl Node {
    pub(super) fn has_mark_spans(&self) -> bool {
        let text = self.text.as_deref().unwrap_or_default();
        self.spans
            .as_deref()
            .is_some_and(|spans| rich::Parts::has_mark(text, spans))
    }
}

/// What a line shows of a mark, from its start in points.
#[derive(Clone, PartialEq)]
pub(super) struct SeenMark {
    mark: TextMark,
    /// The box with the number, unless that is in a line before: where it starts, and how wide it is.
    number: Option<(i32, u32)>,
    /// Where a letter can start after this number, in physical pixels.
    /// Zero for a continuation without a number.
    pub(super) room_end: u32,
    words: Range<i32>,
}
impl SeenMark {
    /// There is a gap between the number and the first letter.
    fn ranges(&self) -> impl Iterator<Item = Range<i32>> {
        let number = self.number.map(|(at, wide)| at..at + wide as i32);
        number
            .into_iter()
            .chain(std::iter::once(self.words.clone()))
    }
    fn is_at(&self, x: i32) -> bool {
        self.ranges().any(|range| range.contains(&x))
    }
    #[cfg(test)]
    pub(super) fn number_end(&self) -> Option<i32> {
        self.number.map(|(at, wide)| at + wide as i32)
    }
}
impl SeenLine {
    /// A button's centre must hit that very reference. Split the line
    /// at the edges of the numbers and the words. Between any two edges
    /// the last active mark wins, just as in SeenText::mark. Record the
    /// first visible piece for each, usually its number.
    fn buttons(&self, view: Rect, high: u32) -> BTreeMap<usize, Rect> {
        let mut edges = Vec::new();
        for (i, mark) in self.marks.iter().enumerate() {
            for range in mark.ranges() {
                let r = Rect::new(self.x + range.start, self.y, range.len() as u32, high);
                let r = layout::clip(view, r);
                if r != EMPTY {
                    edges.push((r.x, false, i));
                    edges.push((r.x + r.w as i32, true, i));
                }
            }
        }
        edges.sort_unstable();
        let mut buttons = BTreeMap::new();
        let mut active = BTreeSet::new();
        let mut start = 0;
        for (x, end, i) in edges {
            if start < x
                && let Some(&which) = active.last()
            {
                let place = Rect::new(start, self.y, (x - start) as u32, high);
                buttons
                    .entry(which)
                    .or_insert_with(|| layout::clip(view, place));
            }
            if end {
                active.remove(&i);
            } else {
                active.insert(i);
            }
            start = x;
        }
        buttons
    }
    /// What this line of a text shows of its marks.
    pub(super) fn marks_of(&self, flow: &Flow, at: usize, scale: u32) -> Vec<SeenMark> {
        let marks = flow.marks_in(at);
        let rooms = self.line.rooms();
        let numbers = &marks[marks.len().saturating_sub(rooms.len())..];
        let before = marks.len() - numbers.len();
        let across = |at: usize| self.across(at).div_ceil(scale) as i32;
        let room = |which: usize| {
            let wide = numbers[which].1.unwrap_or(0) as i32;
            let start = rooms[which].div_ceil(scale) as i32;
            start..start + wide
        };
        // Several can start at one place. Their numbers stand side by side, and then come the words.
        let start_of = |words: &Range<usize>| {
            let last = numbers.partition_point(|its| its.2.start <= words.start);
            let last = last.checked_sub(1);
            let last = last.filter(|last| numbers[*last].2.start == words.start);
            last.map_or_else(|| across(words.start), |last| room(last).end)
        };
        let beside = marks::BESIDE as i32;
        let seen = marks.iter().enumerate().map(|(i, (which, _, words))| {
            let number = i.checked_sub(before).map(room);
            let number = number.map(|room| room.start + beside..room.end - beside);
            let words = match &number {
                Some(number) if words.is_empty() => number.end..number.end,
                _ => {
                    let from = start_of(words);
                    from..across(words.end).max(from)
                }
            };
            SeenMark {
                mark: flow.marks()[*which].clone(),
                number: number.map(|its| (its.start, its.len() as u32)),
                room_end: i
                    .checked_sub(before)
                    .map_or(0, |j| rooms[j] + numbers[j].1.unwrap_or(0) * scale),
                words,
            }
        });
        seen.collect()
    }
}
impl SeenText {
    fn mark(&self, x: i32, y: i32) -> Option<TextMark> {
        let (line, x) = self.line_under(x, y)?;
        // One in another comes later.
        let mut marks = line.marks.iter().rev();
        marks.find(|mark| mark.is_at(x)).map(|its| its.mark.clone())
    }
}
impl Tree {
    /// Whether the marks in this text are there to be pressed.
    pub(super) fn has_text_marks(&self, id: Id) -> bool {
        self.nodes
            .get(&id)
            .is_some_and(|n| n.kind == Kind::Paragraph && n.marks_act && n.has_mark_spans())
    }
    /// The marks of a text that can be pressed, in their order.
    pub(super) fn text_marks_of(&self, id: Id) -> Vec<TextMark> {
        if !self.has_text_marks(id) {
            return Vec::new();
        }
        let wide = self.nodes[&id].rect.w;
        if wide == 0 {
            return Vec::new();
        }
        self.flow(id, wide).marks().to_vec()
    }
    /// Whether this text has this mark now, and it can be pressed.
    pub fn has_text_mark(&self, id: Id, mark: &TextMark) -> bool {
        self.active(id) && self.text_marks_of(id).contains(mark)
    }
    /// Whether Tab stops at a mark of this text.
    pub(super) fn has_stops(&self, id: Id) -> bool {
        !self.text_marks_of(id).is_empty()
    }
    /// The words of a mark as a name on one line, or its number if it has none.
    pub(crate) fn name_of_mark(&self, id: Id, mark: &TextMark) -> String {
        let text = self.nodes[&id].text.as_deref().unwrap_or_default();
        match text.get(mark.words.clone()).map(str::trim) {
            None | Some("") => mark.number.to_string(),
            Some(words) => one_line(words).into_owned(),
        }
    }
    /// The mark in the text with the focus that has the keys. Without one the text itself has them.
    pub fn focused_mark(&self) -> Option<&TextMark> {
        let mark = self.text_mark.as_ref()?;
        self.has_text_mark(self.focus?, mark).then_some(mark)
    }
    /// Give the focus to a mark in a text.
    pub fn focus_mark(&mut self, id: Id, mark: TextMark) -> Result<(), Error> {
        if !self.has_text_mark(id, &mark) {
            return Err(Error::Inactive);
        }
        self.focus(id)?;
        self.text_mark = Some(mark);
        Ok(())
    }
    /// Where Tab goes from here within the text that has the focus: to a mark, or to the text if that is
    /// `None`. Without anything it leaves the text.
    pub(super) fn mark_beside(&self, back: bool) -> Option<Option<TextMark>> {
        let id = self.focus?;
        let marks = self.text_marks_of(id);
        let now = self.focused_mark();
        let at = now.and_then(|now| marks.iter().position(|mark| mark == now));
        match (at, back) {
            (None, false) => marks.first().cloned().map(Some),
            (None, true) => None,
            (Some(at), false) => marks.get(at + 1).cloned().map(Some),
            (Some(0), true) => self.is_long(id).then_some(None),
            (Some(at), true) => Some(marks.get(at - 1).cloned()),
        }
    }
    /// Where Tab stops first in a text that it comes to.
    pub(super) fn first_mark(&self, id: Id, back: bool) -> Option<TextMark> {
        let marks = self.text_marks_of(id);
        if back {
            marks.last().cloned()
        } else {
            marks.first().filter(|_| !self.is_long(id)).cloned()
        }
    }
    /// The mark that a person sees at this point of a text. As with its letters, see
    /// [`text_at`](Self::text_at), that is the one in the last picture.
    pub fn mark_at(&self, id: Id, x: i32, y: i32) -> Option<TextMark> {
        if !self.has_text_marks(id) {
            return None;
        }
        self.text_shown(id)?.mark(x, y)
    }
    /// The mark at this point as the last layout has it, and the text that it is in.
    pub fn mark_under(&self, x: i32, y: i32) -> Option<(Id, TextMark)> {
        let id = self.hit(x, y)?;
        Some((id, self.reference_at(id, x, y)?))
    }
    /// What occupies this point, even when the paragraph is disabled.
    pub(super) fn reference_at(&self, id: Id, x: i32, y: i32) -> Option<TextMark> {
        if !self.has_text_marks(id) {
            return None;
        }
        self.text_seen(id)?.mark(x, y)
    }
    /// The top and the end of the first line of the focused mark.
    pub(super) fn mark_wanted(&self) -> Option<(i64, i64)> {
        let (id, mark) = (self.focus?, self.focused_mark()?);
        let n = &self.nodes[&id];
        let flow = self.flow(id, n.rect.w);
        let which = flow.marks().iter().position(|its| its == mark)?;
        let top = i64::from(n.rect.y) + flow.line_of_mark(which) as i64 * i64::from(n.line_height);
        Some((top, top + i64::from(n.line_height)))
    }
    /// The parts of each mark that are in view, line by line, by its place among all of the text.
    pub(super) fn marks_in_view(&self, id: Id) -> BTreeMap<usize, Vec<Rect>> {
        let mut all = BTreeMap::<usize, Vec<Rect>>::new();
        let n = &self.nodes[&id];
        if n.clip.w == 0 || n.spans.is_none() {
            return all;
        }
        let flow = self.flow(id, n.rect.w);
        if flow.marks().is_empty() {
            return all;
        }
        for at in self.lines_in_view(id, &flow) {
            let Some(line) = self.line_now(id, &flow, at) else {
                continue;
            };
            let marks = flow.marks_in(at);
            for (i, place) in line.buttons(n.clip, n.line_height) {
                all.entry(marks[i].0).or_default().push(place);
            }
        }
        all
    }
    /// The visible parts of the focused mark, one in each line.
    #[cfg(test)]
    pub(super) fn focused_mark_places(&self) -> Option<Vec<Rect>> {
        let (id, mark) = (self.focus?, self.focused_mark()?);
        let at = self.text_marks_of(id).iter().position(|its| its == mark)?;
        Some(self.marks_in_view(id).remove(&at).unwrap_or_default())
    }
    /// The numbers in a line of a text and the lines under their words. `x` is where the line starts, and `row` is its full height.
    pub(super) fn paint_text_marks(
        &self,
        c: &mut Canvas<'_>,
        text: &mut Text,
        s: &Snapshot,
        marks: &[SeenMark],
        focus: Option<&TextMark>,
        (x, row): (i32, Range<i32>),
    ) -> Result<(), Error> {
        let high = (row.len() as u32).saturating_sub(UNDER);
        for its in marks {
            let wide = its.words.len() as u32;
            let under = Rect::new(x + its.words.start, row.end - UNDER as i32, wide, UNDER);
            c.fill(under, Color::rgb(s.theme.seal));
            if let Some((at, wide)) = its.number {
                let box_high = marks::BOX.min(high);
                let y = row.start + (high - box_high) as i32 / 2;
                let place = Rect::new(x + at, y, wide, box_high);
                self.paint_number(c, text, s, its.mark.number, place)?;
                // The number has space on either side. Its words can
                // use their last pixel, so do not frame those letters.
                if focus == Some(&its.mark) {
                    let top = (y - 1).max(row.start);
                    let frame =
                        Rect::new(place.x - 1, top, wide + 2, box_high + 1 + (y - top) as u32);
                    c.outline(frame, Color::rgb(s.theme.outline))
                }
            } else if focus == Some(&its.mark) {
                // The number may have scrolled away. Show keyboard focus
                // on the continuation in the lower half of its underline.
                for dot in (0..wide).step_by(3) {
                    c.fill(
                        Rect::new(under.x + dot as i32, under.y + 1, 1, 1),
                        Color::rgb(s.theme.outline),
                    )
                }
            }
        }
        Ok(())
    }
}
