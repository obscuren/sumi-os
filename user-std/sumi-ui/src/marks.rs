//! Numbered marks at elements and rows, for a reader that points at them, such as the assistant.
//!
//! A mark is a frame around its thing, and a number. The number of an element is beside it if there is
//! room. That of a row is in the row, and the texts of the row are drawn beside it. This is all in the picture:
//! no element gets another size or place when a mark comes or goes, a click hits the same, and a description
//! says the same.
//!
//! A mark belongs to its element, or to the key of its row. So it stays when the rows are sorted or out of
//! view. If the thing goes, the mark goes for good: one that comes later with the same key is another thing.
//!
//! There are few marks and can be many rows. So painting looks for the marks of what is on screen, and never
//! for the rows of the marks.
use super::*;
use sumi_exchange::wire::{MARKS, Mark};
use sumi_gfx::{Canvas, Color, text::Text};

/// How wide the frame is, and that of the mark that stands out. The letters of a row are inside of both.
const FRAME: u32 = 2;
pub(super) const WIDE_FRAME: u32 = 4;
/// Height and minimum width of a number in logical pixels.
pub(super) const BOX: u32 = 17;
pub(super) const BESIDE: u32 = 2;

#[derive(Clone, Copy, PartialEq)]
struct Placed {
    number: u16,
    on: Id,
    kind: Kind,
    /// The set of keys whose uniqueness was checked for this mark.
    version: Option<table::Version>,
    /// The key of a row, and in a table the place that it last had.
    row: Option<(usize, Id)>,
}
#[derive(Clone, Default)]
pub(super) struct Marks {
    all: Vec<Placed>,
    /// The number of the one that stands out, or 0.
    lit: u16,
}
impl Tree {
    pub(super) fn has_marks(&self) -> bool {
        !self.marks.all.is_empty()
    }

    /// Draw a mark at each of these things, and at nothing else. The numbers of the elements are those of the
    /// last description. Returns the numbers of the marks whose things are there.
    ///
    /// One is refused if its thing is not in the window, is in a private part, is a password, or only holds
    /// others. The same goes for a part of a drawing, as only the app knows where that is, and for a second
    /// one with the same number.
    pub fn point(&mut self, names: &semantics::Names, marks: &[Mark]) -> Vec<u16> {
        if marks.len() > MARKS {
            return Vec::new();
        }
        let mut all: Vec<Placed> = Vec::new();
        for mark in marks {
            if mark.number != 0
                && let Some(placed) = self.placed(names, mark)
                && all.iter().all(|other| other.number != mark.number)
            {
                all.push(placed)
            }
        }
        let numbers = all.iter().map(|mark| mark.number).collect();
        let old = std::mem::replace(&mut self.marks, Marks { all, lit: 0 });
        if old.all != self.marks.all || old.lit != 0 {
            let both = old.all.iter().chain(&self.marks.all);
            let all: Vec<Placed> = both.copied().collect();
            for mark in all {
                self.redraw_marked(mark)
            }
        }
        numbers
    }
    /// Let the mark with this number stand out, and no other. With `bring` its thing comes into view. The
    /// focus and the selection stay where they are.
    pub fn light(&mut self, number: u16, bring: bool) {
        let marked = |number| {
            self.marks
                .all
                .iter()
                .find(move |mark| mark.number == number)
        };
        let old = marked(self.marks.lit).copied();
        let mut new = marked(number).copied();
        // A rebuild can have left the row in place but introduced a
        // second row with the same key off screen. Check before scrolling.
        if let Some(mark) = new
            && self.still_marked(mark, false) != new
        {
            self.marks
                .all
                .retain(|m| m.on != mark.on || m.row != mark.row);
            self.redraw_marked(mark);
            new = None;
        }
        self.marks.lit = new.map_or(0, |mark| mark.number);
        if old != new {
            for mark in old.iter().chain(&new) {
                self.redraw_marked(*mark)
            }
        }
        if bring && let Some(mark) = new {
            self.bring_marked(mark)
        }
    }
    fn redraw_marked(&mut self, mark: Placed) {
        match self.nodes.get(&mark.on) {
            Some(n) if mark.row.is_some() => self.mark(n.clip),
            // Its number is beside it, and which side can depend on the other marks.
            Some(_) => self.mark(self.viewport),
            None => (),
        }
    }
    fn placed(&self, names: &semantics::Names, mark: &Mark) -> Option<Placed> {
        let on = names.element(mark.spot.node)?;
        let placed = Placed {
            number: mark.number,
            on,
            kind: self.nodes.get(&on)?.kind,
            version: None,
            row: mark.spot.key.map(|key| (0, key)),
        };
        self.still_marked(placed, false)
    }
    /// The mark as it is now, or `None` if its thing is gone or not for others.
    fn still_marked(&self, mark: Placed, follow: bool) -> Option<Placed> {
        let n = self.nodes.get(&mark.on)?;
        if n.kind != mark.kind
            || n.kind.container()
            || n.kind == Kind::Secret
            || self.in_private(mark.on)
        {
            return None;
        }
        let mut version = None;
        let row = match (mark.row, &n.table) {
            (None, _) => None,
            (Some((was, key)), Some(t)) => {
                version = Some(t.version);
                // Sorting preserves all keys but can change the reachable
                // subset in a table larger than the scrolling limit.
                let same = follow && mark.version == version && t.count <= table::ROWS;
                Some((t.marked_at(key, same.then_some(was))?, key))
            }
            (Some((_, key)), None) if n.kind == Kind::List && n.has_row(key) => Some((0, key)),
            _ => return None,
        };
        Some(Placed {
            row,
            version,
            ..mark
        })
    }
    /// The window has other elements or rows now.
    pub(super) fn follow_marks(&mut self) {
        let all = std::mem::take(&mut self.marks.all);
        self.marks.all = all
            .into_iter()
            .filter_map(|m| self.still_marked(m, true))
            .collect();
        self.check_light();
    }
    /// When rows were rebuilt in place, an unexpected second occurrence
    /// must never acquire a mark as it comes into view.
    pub(super) fn check_marked_rows(&mut self) {
        self.marks.all.retain(|mark| {
            let Some((at, key)) = mark.row else {
                return true;
            };
            let Some(t) = &self.nodes[&mark.on].table else {
                return true;
            };
            t.seen.iter().all(|&(i, row)| row != key || i == at)
        });
        self.check_light();
    }
    fn check_light(&mut self) {
        let lit = self.marks.lit;
        if self.marks.all.iter().all(|mark| mark.number != lit) {
            self.marks.lit = 0
        }
    }
    fn bring_marked(&mut self, mark: Placed) {
        match mark.row {
            Some((at, key)) if self.nodes[&mark.on].table.is_some() => {
                self.show_row(mark.on, at, key)
            }
            Some((_, key)) => self.show_list_row(mark.on, key),
            None => {
                let place = scrollbar::span(self.nodes[&mark.on].rect);
                self.show_around(mark.on, place, false)
            }
        }
    }
    /// The marks of an element, or of one of its rows.
    fn marks_of(&self, (id, row): (Id, Option<Id>)) -> impl Iterator<Item = &Placed> {
        let its = move |mark: &&Placed| (mark.on, mark.row.map(|row| row.1)) == (id, row);
        self.marks.all.iter().filter(its)
    }
    /// A number, and how wide and high its box is.
    fn number_width(&self, number: u16, scale: u8) -> Result<u32, Error> {
        self.texts.borrow_mut().number_width(number, scale)
    }
    /// How wide and high all numbers of an element or a row are, beside each other. It is the same whether
    /// one of them stands out, so nothing moves then.
    fn numbers_size(&self, its: (Id, Option<Id>), scale: u8) -> Result<Size, Error> {
        let mut all = Size::default();
        for mark in self.marks_of(its) {
            all.w += self.number_width(mark.number, scale)?;
            all.h = BOX;
        }
        Ok(all)
    }
    /// A partial number could mean another row. Keep both the frame and
    /// the number out until the row is wide enough for all its marks.
    fn row_numbers(
        &self,
        (id, row): (Id, Id),
        s: &Snapshot,
        scale: u8,
        place: Rect,
    ) -> Result<Option<Rect>, Error> {
        if !self.has_marks() {
            return Ok(None);
        }
        let size = self.numbers_size((id, Some(row)), scale)?;
        // Leave the row visible, including the opposite edge of the
        // highlighted frame, even when the number has five digits.
        if size.w == 0 || size.w + 2 * WIDE_FRAME > place.w || size.h > place.h {
            return Ok(None);
        }
        let x = place.x + s.locale.leading(place.w, size.w, 0) as i32;
        // A parent may leave only part of the row in view. Let a number
        // scroll vertically with the row, but never cut off a digit.
        let strip = Rect::new(x, place.y, size.w, place.h);
        let visible = layout::clip(self.nodes[&id].clip, strip);
        Ok((visible.w == size.w).then(|| Rect::new(x, middle(place, size.h), size.w, size.h)))
    }
    /// What the numbers of a row leave of `room`, which is a part of that row. A row without any keeps it all.
    pub(super) fn beside_numbers(
        &self,
        (id, row): (Id, Id),
        s: &Snapshot,
        scale: u8,
        place: Rect,
        room: Rect,
    ) -> Result<Rect, Error> {
        let Some(numbers) = self.row_numbers((id, row), s, scale, place)? else {
            return Ok(room);
        };
        // Reserve the far edge even before the highlight arrives. A
        // compact theme may have less padding than the frame needs.
        let taken = numbers.w + u32::from(s.theme.spacing);
        let width = place.w.saturating_sub(taken + WIDE_FRAME);
        let x = place.x + if s.locale.rtl() { WIDE_FRAME } else { taken } as i32;
        let free = Rect::new(x, place.y, width, place.h);
        Ok(layout::clip(free, room))
    }
    pub(super) fn paint_frame(
        &self,
        c: &mut Canvas<'_>,
        s: &Snapshot,
        its: (Id, Option<Id>),
        place: Rect,
    ) {
        for mark in self.marks_of(its) {
            let lit = mark.number == self.marks.lit;
            for by in 0..if lit { WIDE_FRAME } else { FRAME } {
                let (w, h) = (
                    place.w.saturating_sub(2 * by),
                    place.h.saturating_sub(2 * by),
                );
                let edge = Rect::new(place.x + by as i32, place.y + by as i32, w, h);
                let ink = Color::rgb(s.theme.seal);
                if its.1.is_some() && by >= u32::from(s.theme.spacing) {
                    // Above and below the letters only the row padding is free.
                    c.fill(Rect::new(edge.x, edge.y, 1, h), ink);
                    c.fill(Rect::new(edge.x + w as i32 - 1, edge.y, 1, h), ink);
                } else {
                    c.outline(edge, ink)
                }
            }
        }
    }
    /// Draw the marks of a row over it, with the numbers where a line starts. Its texts are
    /// [beside them](Self::beside_numbers).
    pub(super) fn paint_row_marks(
        &self,
        c: &mut Canvas<'_>,
        text: &mut Text,
        s: &Snapshot,
        its: (Id, Id),
        place: Rect,
    ) -> Result<(), Error> {
        let Some(numbers) = self.row_numbers(its, s, c.scale(), place)? else {
            return Ok(());
        };
        let its = (its.0, Some(its.1));
        self.paint_frame(c, s, its, place);
        self.paint_numbers(c, text, s, its, numbers)
    }
    pub(super) fn paint_numbers(
        &self,
        c: &mut Canvas<'_>,
        text: &mut Text,
        s: &Snapshot,
        its: (Id, Option<Id>),
        place: Rect,
    ) -> Result<(), Error> {
        let mut before = 0;
        for mark in self.marks_of(its) {
            let wide = self.number_width(mark.number, c.scale())?;
            let x = place.x + s.locale.leading(place.w, wide, before) as i32;
            self.paint_number(c, text, s, mark.number, Rect::new(x, place.y, wide, BOX))?;
            before += wide
        }
        Ok(())
    }
    /// The same box and bold digits on a control, a row or a line of text.
    pub(super) fn paint_number(
        &self,
        c: &mut Canvas<'_>,
        text: &mut Text,
        s: &Snapshot,
        number: u16,
        place: Rect,
    ) -> Result<(), Error> {
        let scale = u32::from(c.scale());
        let line = self.texts.borrow_mut().number(number, true)?;
        c.fill(place, Color::rgb(s.theme.seal));
        let (w, h) = (line.width().div_ceil(scale), line.height().div_ceil(scale));
        let at = (
            place.x + (place.w as i32 - w as i32) / 2,
            place.y + (place.h as i32 - h as i32) / 2,
        );
        text.draw(c, at, &line, Color::rgb(s.theme.title_text))
            .map_err(|_| Error::Text)
    }
    /// Where the numbers of the marked elements stand, of those in `shown`. If neither the element nor
    /// its surroundings have room, draw neither the frame nor the numbers until there is room again.
    pub(super) fn numbers(
        &self,
        shown: &[Id],
        s: &Snapshot,
        scale: u8,
    ) -> Result<Vec<Numbers>, Error> {
        let mut all: Vec<Numbers> = Vec::new();
        for mark in self.marks.all.iter().filter(|mark| mark.row.is_none()) {
            let id = mark.on;
            if all.iter().any(|other| other.on == id) || !shown.contains(&id) {
                continue;
            }
            let size = self.numbers_size((id, None), scale)?;
            let n = &self.nodes[&id];
            let (r, seen) = (n.rect, n.clip);
            let at = |x: i32, y: i32| Rect::new(x, y, size.w, size.h);
            // In a high element they are at the top of what is in view, and never below its end.
            let y = if r.h < 2 * size.h {
                middle(r, size.h)
            } else {
                seen.y.min(r.y + (r.h - size.h) as i32)
            };
            let left = at(r.x.saturating_sub(size.w as i32), y);
            let right = at(r.x.saturating_add(r.w as i32), y);
            let (start, end) = if s.locale.rtl() {
                (right, left)
            } else {
                (left, right)
            };
            let x = r.x + s.locale.leading(r.w, size.w, 0) as i32;
            let above = at(x, r.y.saturating_sub(size.h as i32));
            let below = at(x, r.y.saturating_add(r.h as i32));
            let inside = s.locale.leading(r.w, size.w, r.w.saturating_sub(size.w));
            let inside = at(r.x + inside as i32, y);
            // The state of a box or a choice is where a line starts, so its number is always near the end.
            let choice = matches!(n.kind, Kind::Checkbox | Kind::Radio);
            let fits = layout::clip(seen, inside).w == size.w && size.h <= r.h;
            let mut spare = 0;
            let mut shift = false;
            let mut padded_label = false;
            if fits {
                let gap = u32::from(s.theme.spacing);
                let width = || -> Result<u32, Error> {
                    let line = self.texts.borrow_mut().line(n.face(), &n.label)?;
                    Ok(line.width().div_ceil(scale.into()))
                };
                spare = match n.kind {
                    Kind::Checkbox | Kind::Radio => r.w - n.choice_focus_width(width()?, gap),
                    Kind::Label => {
                        let label = self.texts.borrow_mut().line(n.face(), &n.label)?;
                        let w = label.width().div_ceil(scale.into());
                        let h = label.height().div_ceil(scale.into());
                        padded_label = r.h >= h + 2 * WIDE_FRAME && r.w >= w + 2 * WIDE_FRAME;
                        let pad = if padded_label { WIDE_FRAME } else { 0 };
                        r.w.saturating_sub(w + gap + pad)
                    }
                    Kind::Status(_) if !s.locale.rtl() => r.w.saturating_sub(width()? + gap),
                    Kind::Button | Kind::MenuItem if n.beside.is_none() => {
                        let arrow = if n.arrow { layout::ARROW } else { 0 };
                        let padding = r.w.saturating_sub(width()? + arrow);
                        // Allow for the wide frame and the point by which a press moves the name.
                        shift = n.tab != Some(true) && padding > WIDE_FRAME + size.w + gap;
                        (padding / 2).saturating_sub(gap + 1)
                    }
                    _ => 0,
                }
            }
            let (first, second) = if choice { (end, start) } else { (start, end) };
            let area = self.area_of(id);
            // Only a label with reserved padding or a simple button with
            // sufficient clearance has a safe inset frame. Other controls
            // can use the very edge for text, a caret or a state indicator.
            let plain_button = matches!(n.kind, Kind::Button | Kind::MenuItem)
                && n.tab != Some(true)
                && !n.default_button
                && n.beside.is_none()
                && u32::from(s.theme.spacing) >= WIDE_FRAME;
            let outer = !padded_label && !plain_button;
            let field = self.field_of(id);
            let inside_field = field.map_or(area, |field| {
                layout::clip(area, self.nodes[&field].text_clip())
            });
            let chip = n.parent.filter(|_| n.kind == Kind::Remove);
            let frame_area = chip.map_or(inside_field, |chip| {
                layout::clip(inside_field, chips::within_edge(self.nodes[&chip].rect))
            });
            let typing = |field: Id| {
                let text = self.nodes[&field].text_place();
                edit::place(text, s.theme.spacing.into(), 0).0
            };
            if outer {
                let edge = layout::clip(frame_area, expanded(r, WIDE_FRAME));
                // Only the ring outside the control is painted. Children
                // completely inside it cannot obstruct that ring.
                let in_the_way = |&other: &Id| {
                    let occupied = if Some(other) == field {
                        // The field's text and caret share a line with the
                        // last chip. Its border and bar are outside frame_area.
                        typing(other)
                    } else if Some(other) == chip {
                        self.nodes[&other].chip_text(s.locale.rtl())
                    } else {
                        self.fills(other, id)
                    };
                    let overlap = layout::clip(edge, occupied);
                    layout::clip(r, overlap) != overlap
                };
                if edge == layout::clip(frame_area, r) || shown.iter().any(in_the_way) {
                    continue;
                }
            }
            let free = |place: &Rect| {
                // Above and below the whole number must fit. Beside it, scroll with the element.
                let whole =
                    (*place != above && *place != below) || layout::clip(area, *place) == *place;
                let across = Rect::new(place.x, area.y, place.w, area.h);
                let seen = layout::clip(area, *place);
                let meets = |other: Rect| layout::clip(seen, other) != EMPTY;
                whole
                    && layout::clip(area, across) == across
                    && !all.iter().any(|other| meets(other.place))
                    && !shown.iter().any(|&other| {
                        if Some(other) == field && layout::clip(inside_field, *place) == *place {
                            meets(typing(other))
                        } else {
                            meets(self.fills(other, id))
                        }
                    })
            };
            let inside_fits = spare >= size.w;
            let mut beside = [first, second, above]
                .into_iter()
                .filter(|_| !choice || !inside_fits);
            let mut place = beside.find(free);
            if place.is_none() && !inside_fits {
                if free(&below) {
                    place = Some(below);
                } else if let Some(field) = field {
                    let band = self.nodes[&chip.unwrap_or(id)].rect;
                    place = near_chip(r, band, self.nodes[&field].rect, x, y, size)
                        .find(|rect| layout::clip(area, *rect) == *rect && free(rect));
                }
                if place.is_none() && !shift {
                    continue;
                }
            }
            all.push(Numbers {
                on: id,
                place: place.unwrap_or(inside),
                area: place.map(|_| area),
                outside_frame: outer.then_some(frame_area),
            })
        }
        Ok(all)
    }
    /// The part of the window in which an element can have something beside it: other areas are another matter.
    fn area_of(&self, id: Id) -> Rect {
        let around = std::iter::successors(self.parent(id), |id| self.parent(*id));
        around
            .map(|id| &self.nodes[&id])
            .filter(|n| n.kind == Kind::Scroll || n.has_edge())
            .fold(self.viewport, |area, n| layout::clip(area, n.clip))
    }
    /// The place in which an element draws something that a number of `marked` must not cover. A container
    /// draws nothing where it has no other element, but for its edge and its bar.
    fn fills(&self, id: Id, marked: Id) -> Rect {
        let n = &self.nodes[&id];
        let holds = || {
            let mut around = std::iter::successors(Some(marked), |id| self.parent(*id));
            around.any(|around| around == id)
        };
        if !n.kind.container() || n.has_edge() && !holds() {
            n.clip
        } else {
            n.bar
        }
    }
    #[cfg(test)]
    pub(super) fn number_places(&self, s: &Snapshot, scale: u8) -> Vec<Rect> {
        let mut shown = Vec::new();
        self.shown(self.root, &mut shown);
        let all = self.numbers(&shown, s, scale).unwrap();
        all.into_iter().map(|numbers| numbers.place).collect()
    }
}
/// The numbers of one element.
pub(super) struct Numbers {
    pub on: Id,
    pub place: Rect,
    /// If they are outside of the element: what cuts them off.
    pub area: Option<Rect>,
    /// Where an outer frame may extend past the element.
    pub outside_frame: Option<Rect>,
}
impl Tree {
    pub(super) fn outer_frame(&self, id: Id) -> Rect {
        let lit = self
            .marks_of((id, None))
            .any(|mark| mark.number == self.marks.lit);
        expanded(self.nodes[&id].rect, if lit { WIDE_FRAME } else { FRAME })
    }
}
/// A chip rarely has space at its sides. Try above and below the
/// whole chip, then just outside the field if still near the target.
fn near_chip(
    r: Rect,
    band: Rect,
    field: Rect,
    x: i32,
    y: i32,
    size: Size,
) -> impl Iterator<Item = Rect> {
    let at = |x: i32, y: i32| Rect::new(x, y, size.w, size.h);
    let bottom = |r: Rect| r.y.saturating_add(r.h as i32);
    let right_edge = |r: Rect| r.x.saturating_add(r.w as i32);
    let nearby = [
        (0, at(x, band.y.saturating_sub(size.h as i32))),
        (0, at(x, bottom(band))),
        (
            r.y.saturating_sub(field.y),
            at(x, field.y.saturating_sub(size.h as i32)),
        ),
        (
            bottom(field).saturating_sub(bottom(r)),
            at(x, bottom(field)),
        ),
        (
            r.x.saturating_sub(field.x),
            at(field.x.saturating_sub(size.w as i32), y),
        ),
        (
            right_edge(field).saturating_sub(right_edge(r)),
            at(right_edge(field), y),
        ),
    ];
    nearby
        .into_iter()
        .filter(|(distance, _)| (0..=BOX as i32).contains(distance))
        .map(|(_, rect)| rect)
}
fn expanded(r: Rect, by: u32) -> Rect {
    Rect::new(
        r.x.saturating_sub(by as i32),
        r.y.saturating_sub(by as i32),
        r.w.saturating_add(2 * by),
        r.h.saturating_add(2 * by),
    )
}
impl Node {
    /// Whether this container draws something of its own around what is in it.
    fn has_edge(&self) -> bool {
        self.ground.is_some() || matches!(self.kind, Kind::Dialog | Kind::MenuBar | Kind::StatusBar)
    }
}
fn middle(place: Rect, high: u32) -> i32 {
    place.y + (place.h as i32 - high as i32) / 2
}
