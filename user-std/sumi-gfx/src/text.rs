//! One-line UI layout. Distances in a completed line are physical pixels.
//! Keep UTF-8 offsets and never truncate inside a grapheme. The current
//! fonts cover simple runs. This is not a complex-script shaping engine.
use super::{Canvas, Color, Rect};
mod breaks;
mod cjk;
mod font;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
enum Source {
    Primary(Face),
    Arabic,
    Cjk { width: u8 },
}

// Only layout() and wrap() reference the fallback tables. Carry their address through
// draw() so primary-only processes can omit both tables at link time.
struct Fallback {
    arabic: &'static [u8],
    cjk: &'static cjk::Rows,
}

type Resources = Option<&'static Fallback>;

impl Source {
    fn font(self, resources: Resources) -> Result<&'static Font, Error> {
        static ARABIC: OnceLock<Result<Font, Error>> = OnceLock::new();
        match self {
            Self::Primary(face) => face.font(),
            Self::Arabic => {
                let bytes = resources.ok_or(Error::Font)?.arabic;
                ARABIC
                    .get_or_init(|| Font::parse(bytes))
                    .as_ref()
                    .map_err(|e| *e)
            }
            Self::Cjk { .. } => Err(Error::Font),
        }
    }
}
use breaks::{Gap, gap};
use font::Font;
use std::{
    collections::{BTreeMap, VecDeque},
    ops::Range,
    sync::OnceLock,
};
use unicode_segmentation::UnicodeSegmentation;
#[cfg(test)]
mod tests;

pub const MAX_BYTES: usize = 256 * 1024;
pub const MAX_GLYPHS: usize = 512;
pub const MAX_LINE: usize = 8192;
/// If text is added at the end, [`wrap`] can change so many of the last lines, and none before them.
/// Most take a letter that gets narrower by what is added to it. If it is the last one of an address
/// that takes four lines, the address can have room on one of its own after that.
pub const OPEN_LINES: usize = 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq, PartialOrd, Ord)]
pub enum Face {
    Ui,
    Title,
    Mono,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Font,
    Size,
    TooLong,
    Control,
    Scale,
    Mask,
}
impl Face {
    fn font(self) -> Result<&'static Font, Error> {
        static FONTS: [OnceLock<Result<Font, Error>>; 3] = [const { OnceLock::new() }; 3];
        FONTS[self as usize]
            .get_or_init(|| {
                let bytes: &'static [u8] = match self {
                    Self::Ui => include_bytes!("../../../assets/fonts/IBMPlexSans-Regular.ttf"),
                    Self::Title => include_bytes!("../../../assets/fonts/IBMPlexSans-SemiBold.ttf"),
                    Self::Mono => include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf"),
                };
                Font::parse(bytes)
            })
            .as_ref()
            .map_err(|e| *e)
    }
    fn resolve(
        self,
        c: char,
        resources: Resources,
        width: u8,
    ) -> Result<Option<(Source, u16)>, Error> {
        let fallback = match self {
            Self::Mono | Self::Title => Self::Ui,
            Self::Ui => Self::Mono,
        };
        for face in [self, fallback] {
            if face != self && resources.is_none() {
                break;
            }
            let i = face.font()?.lookup_glyph_index(c);
            if i != 0 {
                return Ok(Some((Source::Primary(face), i)));
            }
        }
        if resources.is_some() {
            if let Some(i) = cjk::index(c) {
                return Ok(Some((Source::Cjk { width }, i)));
            }
            if matches!(c as u32, 0x600..=0x6ff | 0x750..=0x77f | 0x870..=0x8ff | 0xfb50..=0xfdff | 0xfe70..=0xfeff)
            {
                let i = Source::Arabic.font(resources)?.lookup_glyph_index(c);
                if i != 0 {
                    return Ok(Some((Source::Arabic, i)));
                }
            }
        }
        Ok(None)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct Key {
    face: Source,
    px: u8,
    index: u16,
}
struct Glyph {
    key: Key,
    x: i32,
    y: i32,
    w: usize,
    h: usize,
}
pub struct Line {
    resources: Resources,
    scale: u8,
    baseline: u32,
    height: u32,
    ink: Option<Rect>,
    missing: usize,
    glyphs: Vec<Glyph>,
    ends: Vec<(usize, u32)>,
    rooms: Vec<u32>,
}
impl Line {
    pub fn width(&self) -> u32 {
        self.ends.last().map_or(0, |p| p.1)
    }
    pub fn height(&self) -> u32 {
        self.height
    }
    pub fn baseline(&self) -> u32 {
        self.baseline
    }
    pub fn ink(&self) -> Option<Rect> {
        self.ink
    }
    pub fn missing(&self) -> usize {
        self.missing
    }
    /// Where each reserved space starts, in physical pixels from the start of the line.
    pub fn rooms(&self) -> &[u32] {
        &self.rooms
    }
    /// How wide so many bytes of it are.
    pub fn prefix_width(&self, bytes: usize) -> u32 {
        let end = self.ends.iter().find(|end| end.0 >= bytes);
        end.map_or(self.width(), |end| end.1)
    }
    /// How wide it is up to each of these places, which are bytes in rising order. This goes through the
    /// line only once.
    pub fn widths(&self, places: impl IntoIterator<Item = usize>) -> impl Iterator<Item = u32> {
        let mut ends = self.ends.iter().peekable();
        places.into_iter().map(move |bytes| {
            while ends.next_if(|end| end.0 < bytes).is_some() {}
            match ends.peek() {
                _ if bytes == 0 => 0,
                Some(end) => end.1,
                None => self.width(),
            }
        })
    }
    /// UTF-8 byte length of the longest complete prefix that fits.
    pub fn prefix(&self, width: u32) -> usize {
        self.ends
            .iter()
            .rev()
            .find(|e| e.1 <= width)
            .map_or(0, |e| e.0)
    }
}
static FALLBACK: Fallback = Fallback {
    arabic: include_bytes!("../../../assets/fonts/IBMPlexSansArabic-Regular.ttf"),
    cjk: include_bytes!("../../../assets/fonts/cjk.bin"),
};
pub fn layout(text: &str, face: Face, size: u8, scale: u8) -> Result<Line, Error> {
    layout_run(text, face, size, scale, Some(&FALLBACK))
}
/// Use only the selected face in memory-constrained services. A client
/// title cannot force the compositor to parse another font.
pub fn layout_primary(text: &str, face: Face, size: u8, scale: u8) -> Result<Line, Error> {
    layout_run(text, face, size, scale, None)
}
// Match the two Latin dead keys supplied by the initial keyboard layout.
// Preserve the original cluster's byte offset and length for caret movement.
fn accent(cluster: &str) -> Option<char> {
    let mut chars = cluster.chars();
    let base = chars.next()?;
    let forms = match chars.next()? {
        '\u{300}' => "àèìòùÀÈÌÒÙ",
        '\u{301}' => "áéíóúÁÉÍÓÚ",
        _ => return None,
    };
    if chars.next().is_some() {
        return None;
    }
    forms.chars().nth("aeiouAEIOU".find(base)?)
}
/// A character with its glyph, and how far that goes.
type Known = (char, Source, u16, f32);
/// How many of them `wrap` remembers.
const LATELY: usize = 1024;
/// One face in one size.
struct Hand {
    face: Face,
    size: f32,
    px: u8,
    /// How wide each letter of the fixed face is.
    cell: f32,
    cjk: u8,
    /// What `wrap` looked up lately, as to ask the fonts for each letter again takes much longer. A
    /// place is taken by the last one that belongs there, so this never grows.
    lately: Vec<Option<Known>>,
}
impl Hand {
    fn new(face: Face, size: u8, scale: u8) -> Result<Self, Error> {
        if !(8..=40).contains(&size) {
            return Err(Error::Size);
        }
        if !(1..=2).contains(&scale) {
            return Err(Error::Scale);
        }
        let px = size * scale;
        let size = f32::from(px);
        let cell = face.font()?.metrics('M', size).advance_width;
        let cell = cell.round().max(1.0);
        Ok(Self {
            face,
            size,
            px,
            cell,
            cjk: if face == Face::Mono { cell as u8 } else { px },
            lately: Vec::new(),
        })
    }
}
/// How a part of a text is set that is in two faces, see [`Mixed`].
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub enum Set {
    /// In [`Face::Ui`].
    #[default]
    Text,
    /// In [`Face::Mono`]. Its lines end where those of a text do.
    Code,
    /// In [`Face::Mono`]. A line in it ends at the last letter that has room, and a space is a letter as
    /// any other. Before and after it a line can end, too.
    Block,
}
/// From which byte on a text is set how, sorted by the bytes. Before the first one it is a text.
pub type Sets = [(usize, Set)];
/// Space for drawing inline content outside the text. Each pair gives a byte offset and
/// a width in physical pixels. Sort by byte offset and keep coincident entries in drawing order.
/// Space goes before the grapheme at the offset, after it if the offset falls inside it,
/// or after the text at its end.
///
/// Keep consecutive rooms together with their word when they fit on a line.
/// Otherwise the line can break between rooms, including on an empty final line.
pub type Rooms = [(usize, u32)];
/// The width of the next room if the pen has reached its byte offset.
fn room_at(rooms: &Rooms, passed: usize, place: usize) -> Option<u32> {
    let room = rooms.get(passed).filter(|room| room.0 <= place);
    room.map(|room| room.1)
}
/// Counts of bytes and rooms consumed at a possible line break.
type End = (usize, usize);
/// A break here would consume neither bytes nor rooms.
const NOWHERE: End = (0, 0);
/// Goes through a text and the way it is set.
struct Reading<'a> {
    sets: &'a Sets,
    /// How many of them begin at the last letter or before it.
    begun: usize,
}
impl<'a> Reading<'a> {
    fn new(sets: &'a Sets) -> Self {
        Self { sets, begun: 0 }
    }
    fn at(&mut self, place: usize) -> Set {
        let begins = |at: usize| self.sets.get(at).is_some_and(|set| set.0 <= place);
        let here = (self.begun == 0 || begins(self.begun - 1)) && !begins(self.begun);
        if !here {
            self.begun = self.sets.partition_point(|set| set.0 <= place)
        }
        let last = self.begun.checked_sub(1);
        last.map_or(Set::Text, |last| self.sets[last].1)
    }
}
/// Where the next letter goes. `layout` and `wrap` both write with it, so that they agree on how wide
/// a text is.
struct Pen {
    hand: Hand,
    /// The other face of a text in two.
    other: Option<Hand>,
    resources: Resources,
    at: f32,
    /// Where the last letter ends as it is drawn, which is from a whole pixel on. Its own place can be
    /// half a pixel before or after that.
    drawn: f32,
    previous: Option<(Source, u16)>,
    /// The glyphs of one letter, here so that not each letter needs memory of its own.
    run: Vec<(Source, u16)>,
    /// How many bytes `first_line` went through.
    #[cfg(test)]
    read: usize,
}
impl Pen {
    fn new(face: Face, size: u8, scale: u8, resources: Resources) -> Result<Self, Error> {
        Ok(Self {
            hand: Hand::new(face, size, scale)?,
            other: None,
            resources,
            at: 0.0,
            drawn: 0.0,
            previous: None,
            run: Vec::new(),
            #[cfg(test)]
            read: 0,
        })
    }
    /// Go to the start of another line.
    fn restart(&mut self) {
        self.at = 0.0;
        self.drawn = 0.0;
        self.previous = None
    }
    /// Take the face for what comes next. A face starts at a whole pixel, and never over the letter
    /// before it.
    fn take(&mut self, set: Set) {
        let Some(other) = &mut self.other else { return };
        if (self.hand.face == Face::Mono) == (set == Set::Text) {
            std::mem::swap(&mut self.hand, other);
            self.at = self.at.max(self.drawn).ceil();
            self.drawn = self.at;
            self.previous = None
        }
    }
    /// Reserve whole pixels and return the start of the space.
    fn leave(&mut self, room: u32) -> Result<u32, Error> {
        let start = self.at.max(self.drawn).ceil();
        if room > 0 {
            self.at = start + room as f32;
            // Beyond this the pen cannot distinguish adjacent pixels, and an arbitrary
            // reservation could even overflow the signed position of the next glyph.
            if self.at >= (1 << f32::MANTISSA_DIGITS) as f32 {
                return Err(Error::TooLong);
            }
            self.drawn = self.at;
            self.previous = None
        }
        Ok(start as u32)
    }
    /// Go on by a letter that is `advance` wide.
    ///
    /// Behind a space the next word starts at a whole pixel, and never sooner than the space ends. With
    /// both words drawn at the nearest pixel, a third of the space could be lost between them, as it is
    /// only three pixels wide at the usual size.
    fn step(&mut self, letter: &str, advance: f32) {
        if matches!(letter, " " | "\u{a0}") {
            self.drawn += advance;
            self.at = self.drawn.ceil()
        } else {
            self.drawn = self.at.round() + advance;
            self.at += advance
        }
    }
    /// As `letter`, but only to go on.
    fn skip(&mut self, letter: &str) -> Result<(), Error> {
        if self.hand.face == Face::Mono {
            self.at += self.hand.cell;
            return Ok(());
        }
        let mut chars = letter.chars();
        let (Some(c), None) = (chars.next(), chars.next()) else {
            return self.letter(letter, |_, _, _, _, _| ()).map(drop);
        };
        let resources = self.resources;
        let Hand {
            face,
            size,
            cjk,
            ref mut lately,
            ..
        } = self.hand;
        lately.resize(LATELY, None);
        let place = &mut lately[c as usize % LATELY];
        let (source, index, advance) = match *place {
            Some((known, source, index, advance)) if known == c => (source, index, advance),
            _ => {
                let glyph = |c| face.resolve(c, resources, cjk);
                let (source, index) = match glyph(c)? {
                    Some(glyph) => glyph,
                    None => glyph('\u{fffd}')?.unwrap_or((Source::Primary(face), 0)),
                };
                let advance = match source {
                    Source::Cjk { width } => width.into(),
                    _ => {
                        let font = source.font(resources)?;
                        font.metrics_indexed(index, size).advance_width
                    }
                };
                *place = Some((c, source, index, advance));
                (source, index, advance)
            }
        };
        let last = self.previous.take();
        if !matches!(source, Source::Cjk { .. }) {
            if let Some((_, last)) = last.filter(|(font, _)| *font == source) {
                let kern = source.font(resources)?;
                let kern = kern.horizontal_kern_indexed(last, index, size);
                self.at += kern.unwrap_or(0.0)
            }
            self.previous = Some((source, index))
        }
        self.step(letter, advance);
        Ok(())
    }
    /// Go on by one letter. `glyph` gets each glyph of it, with its size and where it starts. Returns
    /// whether there is a glyph for it.
    fn letter(
        &mut self,
        cluster: &str,
        mut glyph: impl FnMut(Source, u16, u8, font::Metrics, f32),
    ) -> Result<bool, Error> {
        let (face, resources, size) = (self.hand.face, self.resources, self.hand.size);
        let mut known = true;
        let mut run = std::mem::take(&mut self.run);
        run.clear();
        let mut bytes = [0; 4];
        let display = accent(cluster)
            .map(|c| &*c.encode_utf8(&mut bytes))
            .unwrap_or(cluster);
        for c in display.chars() {
            if let Some(pair) = face.resolve(c, resources, self.hand.cjk)? {
                run.push(pair)
            } else {
                // Draw a single visible replacement per unsupported cluster.
                run.clear();
                run.push(
                    face.resolve('\u{fffd}', resources, self.hand.cjk)?
                        .unwrap_or((Source::Primary(face), 0)),
                );
                known = false;
                break;
            }
        }
        let start = self.at;
        for &(f, index) in &run {
            let (m, px) = if let Source::Cjk { width } = f {
                self.previous = None;
                (
                    font::Metrics {
                        xmin: 0,
                        ymin: -i32::from(self.hand.px / 8),
                        width: usize::from(width),
                        height: usize::from(self.hand.px),
                        advance_width: f32::from(width),
                    },
                    self.hand.px,
                )
            } else {
                let font = f.font(resources)?;
                if face != Face::Mono
                    && let Some((prev, i)) = self.previous
                    && prev == f
                {
                    self.at += font.horizontal_kern_indexed(i, index, size).unwrap_or(0.0);
                }
                self.previous = Some((f, index));
                let mut m = font.metrics_indexed(index, size);
                let mut px = self.hand.px;
                if f == Source::Arabic && face == Face::Mono {
                    // Outward rounding of bearings may add an extra pixel.
                    while m.width > self.hand.cell as usize && px > 1 {
                        px = (f32::from(px) * self.hand.cell / m.width as f32)
                            .floor()
                            .max(1.0) as u8;
                        m = font.metrics_indexed(index, f32::from(px));
                    }
                    m.xmin = (self.hand.cell as i32 - m.width as i32) / 2;
                }
                (m, px)
            };
            let advance = m.advance_width;
            glyph(f, index, px, m, self.at);
            if face != Face::Mono {
                self.step(cluster, advance)
            }
        }
        if face == Face::Mono {
            self.at = start + self.hand.cell
        }
        self.run = run;
        Ok(known)
    }
    /// How far the text goes so far, in pixels of the screen.
    fn width(&self) -> u32 {
        self.at.ceil() as u32
    }
    /// How many bytes of a text without a line break go on its first line, see [`wrap`], and how many of the
    /// rooms. The text starts at `from` in what the sets and the rooms count.
    fn first_line(
        &mut self,
        text: &str,
        from: usize,
        (sets, rooms): (&mut Reading<'_>, &Rooms),
        width: u32,
    ) -> Result<End, Error> {
        self.fit_line(text, from, (sets, rooms), width, false)
    }
    fn fit_line(
        &mut self,
        text: &str,
        from: usize,
        (sets, rooms): (&mut Reading<'_>, &Rooms),
        width: u32,
        references: bool,
    ) -> Result<End, Error> {
        self.restart();
        let all = text;
        // One letter can be as long as the text, and its end does not matter beyond a line. So much is
        // always more than a line, also if a character is cut there.
        let text = &text[..text.floor_char_boundary(MAX_LINE + 4)];
        // Where the last word starts that is not the first, and the last place inside it where it can
        // be broken.
        let (mut word, mut inside) = (NOWHERE, NOWHERE);
        // The letter before this one, and where the last one starts that is no space.
        let mut last = "";
        let mut solid = NOWHERE;
        let mut after_space = false;
        let mut block = false;
        let mut passed = 0;
        for (at, letter) in text.grapheme_indices(true) {
            #[cfg(test)]
            {
                self.read += letter.len()
            }
            if letter.starts_with(char::is_control) {
                return Err(Error::Control);
            }
            let set = sets.at(from + at);
            self.take(set);
            let place = (at, passed);
            let was_block = std::mem::replace(&mut block, set == Set::Block);
            if block || was_block {
                word = place
            }
            let space = !block && letter.chars().all(is_space);
            let has_room = room_at(rooms, passed, from + at).is_some();
            if (!space || has_room) && at > 0 && !block {
                let gap = if after_space {
                    Gap::Word
                } else if has_room {
                    Gap::Closed
                } else {
                    gap(&text[..at], last, letter)
                };
                match gap {
                    Gap::Word => word = place,
                    Gap::Hyphen | Gap::Address => inside = place,
                    Gap::Closed => (),
                }
            }
            // What is drawn before this letter takes the one before it along.
            let mut cut = if has_room && !after_space {
                solid
            } else {
                NOWHERE
            };
            (last, after_space) = (letter, space);
            if !space {
                solid = place
            }
            let mut too_wide = false;
            while !too_wide && let Some(room) = room_at(rooms, passed, from + at) {
                self.leave(room)?;
                passed += 1;
                too_wide = self.width() > width && (at, passed - 1) != NOWHERE
            }
            let several = passed - place.1 > 1;
            // With general reservations a word can take just the last
            // one along when the whole group makes the word too long.
            // References all point at this letter, so once it fits we
            // never reopen the group to make room for a later letter.
            if several && !references && !block && at == 0 {
                inside = (at, passed - 1);
            }
            let too_long = at + letter.len() > MAX_LINE;
            // Wrap the rooms first, even if the following letter needs a forced byte break.
            if too_long && at == 0 && !too_wide {
                return Ok((text.floor_char_boundary(MAX_LINE), passed));
            }
            if !too_long && !too_wide {
                self.skip(letter)?;
                // A space may go beyond the width.
                too_wide = !space && self.width() > width && (at > 0 || several)
            }
            if too_long && space {
                return Ok(place);
            }
            if too_long || too_wide {
                // A break between numbers is a last resort. Try the
                // group with this letter on a fresh line. Once the
                // letter fits, later letters cannot split the group.
                if several {
                    if at != 0 && self.group_fits(letter, from + at, &rooms[place.1..], width)? {
                        cut = place;
                    } else {
                        inside = (at, passed - 1);
                    }
                }
                let ends = [word, inside, cut, place];
                return self.end_line(all, from, (sets, rooms), width, ends);
            }
        }
        // What is at the end takes the last word along, or else the last letter.
        let end = all.len();
        let place = (end, passed);
        while let Some(room) = room_at(rooms, passed, from + end) {
            if passed > place.1 {
                inside = (end, passed)
            }
            self.leave(room)?;
            passed += 1;
            if self.width() > width && (end, passed - 1) != NOWHERE {
                let ends = [word, inside, solid, place];
                return self.end_line(all, from, (sets, rooms), width, ends);
            }
        }
        Ok((end, passed))
    }
    /// The current face is already that of the letter. Only called
    /// when the line ends, so the pen can start over.
    fn group_fits(
        &mut self,
        letter: &str,
        at: usize,
        rooms: &Rooms,
        width: u32,
    ) -> Result<bool, Error> {
        self.restart();
        for &(place, room) in rooms {
            if place > at {
                break;
            }
            self.leave(room)?;
            if self.width() > width {
                return Ok(false);
            }
        }
        self.skip(letter)?;
        Ok(self.width() <= width)
    }
    /// Break before the last word or inside it. If neither works, move the letter beside
    /// the room to the next line when that leaves something on this one.
    fn end_line(
        &mut self,
        all: &str,
        from: usize,
        (sets, rooms): (&mut Reading<'_>, &Rooms),
        width: u32,
        [word, inside, cut, place]: [End; 4],
    ) -> Result<End, Error> {
        // The first word is too wide for a line of its own, as this is one.
        let broken = inside > word
            && (word == NOWHERE || {
                let rest = (sets, &rooms[word.1..]);
                !self.is_whole(&all[word.0..], from + word.0, rest, width)?
            });
        let end = [if broken { inside } else { word }, cut, place];
        Ok(end.into_iter().find(|end| *end != NOWHERE).unwrap_or(place))
    }
    /// Whether the word at the start of this text is an address, or has several rooms at one place, and fits
    /// on a line of its own. Any other word may break at a hyphen also if it fits there.
    fn is_whole(
        &mut self,
        text: &str,
        from: usize,
        (sets, rooms): (&mut Reading<'_>, &Rooms),
        width: u32,
    ) -> Result<bool, Error> {
        self.restart();
        let mut whole = false;
        let mut passed = 0;
        // The rooms before the letter at this place, or none if they are too wide.
        let mut leave = |pen: &mut Self, at: usize| {
            let before = passed;
            while let Some(room) = room_at(rooms, passed, from + at) {
                pen.leave(room).ok()?;
                passed += 1;
                if pen.width() > width {
                    return None;
                }
            }
            Some(passed - before)
        };
        let mut last = "";
        for (at, letter) in text.grapheme_indices(true) {
            #[cfg(test)]
            {
                self.read += letter.len()
            }
            let set = sets.at(from + at);
            if set == Set::Block {
                return Ok(whole);
            }
            let Some(rooms) = leave(self, at) else {
                return Ok(false);
            };
            whole |= rooms > 1;
            if letter.chars().all(is_space) {
                return Ok(whole);
            }
            if at > 0 && rooms == 0 {
                match gap(&text[..at], last, letter) {
                    Gap::Word => return Ok(whole),
                    Gap::Address => whole = true,
                    Gap::Hyphen | Gap::Closed => (),
                }
            }
            last = letter;
            if at + letter.len() > MAX_LINE {
                return Ok(false);
            }
            self.take(set);
            self.skip(letter)?;
            if self.width() > width {
                return Ok(false);
            }
        }
        Ok(leave(self, text.len()).is_some_and(|rooms| whole || rooms > 1))
    }
}
fn layout_run(
    text: &str,
    face: Face,
    size: u8,
    scale: u8,
    resources: Resources,
) -> Result<Line, Error> {
    if text.len() > MAX_LINE {
        return Err(Error::TooLong);
    }
    let mut pen = Pen::new(face, size, scale, resources)?;
    if text.chars().any(char::is_control) {
        return Err(Error::Control);
    }
    let (baseline, height) = face.font()?.line(pen.hand.size);
    set_line(text, &mut pen, (&[], &[]), (baseline, height), scale)
}
fn set_line(
    text: &str,
    pen: &mut Pen,
    (sets, rooms): (&Sets, &Rooms),
    (baseline, height): (u32, u32),
    scale: u8,
) -> Result<Line, Error> {
    let resources = pen.resources;
    let mut sets = Reading::new(sets);
    let mut line = Line {
        resources,
        scale,
        baseline,
        height,
        ink: None,
        missing: 0,
        glyphs: Vec::new(),
        ends: Vec::new(),
        rooms: Vec::new(),
    };
    let mut bounds: Option<super::Bounds> = None;
    for (offset, cluster) in text.grapheme_indices(true) {
        pen.take(sets.at(offset));
        while let Some(room) = room_at(rooms, line.rooms.len(), offset) {
            line.rooms.push(pen.leave(room)?)
        }
        let known = pen.letter(cluster, |face, index, px, m, at| {
            if m.width != 0 && m.height != 0 {
                let x = at.round() as i32 + m.xmin;
                let y = baseline as i32 - m.ymin - m.height as i32;
                let a = Rect::new(x, y, m.width as u32, m.height as u32).physical(1);
                bounds = Some(bounds.map_or(a, |old| old.union(a)));
                line.glyphs.push(Glyph {
                    key: Key { face, px, index },
                    x,
                    y,
                    w: m.width,
                    h: m.height,
                });
            }
        })?;
        line.missing += usize::from(!known);
        line.ends.push((offset + cluster.len(), pen.width()))
    }
    let before = line.rooms.len();
    while let Some(room) = room_at(rooms, line.rooms.len(), text.len()) {
        line.rooms.push(pen.leave(room)?)
    }
    if line.rooms.len() > before {
        // Keep the text prefix and the full width at the same final byte, even on an empty line.
        if text.is_empty() {
            line.ends.push((0, 0))
        }
        line.ends.push((text.len(), pen.width()))
    }
    line.ink = bounds.map(|b| {
        Rect::new(
            b.x as i32,
            b.y as i32,
            (b.r - b.x) as u32,
            (b.b - b.y) as u32,
        )
    });
    Ok(line)
}
/// After these a line can end. The spaces that keep two words together are not among them.
fn is_space(c: char) -> bool {
    c.is_whitespace() && !matches!(c, '\u{a0}' | '\u{2007}' | '\u{202f}')
}
/// Where each line of a text is, if none may be wider than `width`, in pixels of the screen. There is
/// at least one. A line break, `\n` or `\r\n`, ends a line and is in none. Any other control character
/// is an error.
///
/// A line that is too wide ends
///
/// - after a space. The spaces there belong to it, though they may go beyond the width;
/// - after a hyphen between two letters or digits. A minus sign stays with its number, and the first
///   hyphens of an option such as `--boots` with its name;
/// - between two Chinese, Japanese or Korean letters, but not before a sign that closes something or
///   after one that opens something;
/// - in a web address or a path after `/`, `?`, `&`, `=`, `.` or a hyphen, but only if all of it has no
///   room on a line of its own. Any word with one of the first five signs inside counts as one, but a
///   point between two digits, as in `3.14`, is none of them.
///
/// A word that is wider than a whole line and has no such place breaks between two letters. So does
/// what would be longer than [`MAX_LINE`]. A line has at least one letter, also if not even that fits,
/// and a letter is cut only if it alone has more than `MAX_LINE` bytes.
///
/// In less width a text can have fewer lines, if an address in it does not get a line of its own any
/// more.
///
/// If text is added at the end, at most the last [`OPEN_LINES`] change.
///
/// ```
/// use sumi_gfx::text::{Face, wrap};
/// let text = "to be or\nnot to be";
/// let lines = wrap(text, Face::Mono, 13, 1, 5 * 8)?;
/// let lines: Vec<_> = lines.into_iter().map(|line| &text[line]).collect();
/// assert_eq!(lines, ["to be ", "or", "not ", "to be"]);
/// # Ok::<(), sumi_gfx::text::Error>(())
/// ```
pub fn wrap(
    text: &str,
    face: Face,
    size: u8,
    scale: u8,
    width: u32,
) -> Result<Vec<Range<usize>>, Error> {
    let mut pen = Pen::new(face, size, scale, Some(&FALLBACK))?;
    let mut lines = Vec::new();
    let mut start = 0;
    for source in text.split_inclusive('\n') {
        let line = source.strip_suffix("\r\n").or(source.strip_suffix('\n'));
        let line = line.unwrap_or(source);
        if line.chars().any(char::is_control) {
            return Err(Error::Control);
        }
        let mut at = 0;
        loop {
            let none = (&mut Reading::new(&[]), &[][..]);
            let end = at + pen.first_line(&line[at..], 0, none, width)?.0;
            lines.push(start + at..start + end);
            at = end;
            if at == line.len() {
                break;
            }
        }
        start += source.len()
    }
    if lines.is_empty() {
        lines.push(0..0)
    }
    Ok(lines)
}
/// Sets a text in two faces, [`Face::Ui`] and [`Face::Mono`], line by line.
///
/// All its lines are equally high and have their letters on the same line, whether or not both faces are
/// in them.
///
/// ```
/// use sumi_gfx::text::{Mixed, Set};
/// let mut mixed = Mixed::new(13, 14, 1)?;
/// let text = "Type ls -l /home";
/// // From byte 5 on it is code, and that can be broken at any letter.
/// let sets = [(5, Set::Block)];
/// let end = mixed.first_line(text, 0, &sets, 70)?;
/// assert_eq!(&text[..end], "Type ls -");
/// assert_eq!(mixed.layout(&text[..end], &sets)?.height(), mixed.height());
/// # Ok::<(), sumi_gfx::text::Error>(())
/// ```
pub struct Mixed {
    pen: Pen,
    baseline: u32,
    height: u32,
    scale: u8,
}
impl Mixed {
    /// With the sizes of both faces.
    pub fn new(ui: u8, mono: u8, scale: u8) -> Result<Self, Error> {
        let mut pen = Pen::new(Face::Ui, ui, scale, Some(&FALLBACK))?;
        let mono = Hand::new(Face::Mono, mono, scale)?;
        let (baseline, height) = Face::Ui.font()?.line(pen.hand.size);
        let (other, high) = Face::Mono.font()?.line(mono.size);
        pen.other = Some(mono);
        let below = (height - baseline).max(high - other);
        let baseline = baseline.max(other);
        Ok(Self {
            pen,
            baseline,
            height: baseline + below,
            scale,
        })
    }
    /// How high each line is, in pixels of the screen.
    pub fn height(&self) -> u32 {
        self.height
    }
    /// How many bytes of a text go on its first line, by the rules of [`wrap`] and [`Set`]. The text has
    /// no line break, and starts at `from` in what the sets count.
    pub fn first_line(
        &mut self,
        text: &str,
        from: usize,
        sets: &Sets,
        width: u32,
    ) -> Result<usize, Error> {
        Ok(self.first_line_with_rooms(text, from, sets, &[], width)?.0)
    }
    /// Wrap one line as in [`Self::first_line`], allowing space for [`Rooms`].
    /// Returns the counts of text bytes and rooms consumed. A line of just rooms can consume
    /// zero bytes. Advance both counts before wrapping the next line.
    ///
    /// Give text without a line break. Its first byte is `from` in the offsets of `sets` and
    /// `rooms`. Pass only rooms left after the previous lines. A reservation that leaves
    /// the pen unable to distinguish adjacent pixels returns [`Error::TooLong`].
    ///
    /// ```
    /// use sumi_gfx::text::Mixed;
    /// let mut mixed = Mixed::new(13, 14, 1)?;
    /// let text = "Order";
    /// let rooms = [(0, 17), (0, 20)];
    /// let (bytes, count) = mixed.first_line_with_rooms(text, 0, &[], &rooms, 100)?;
    /// assert_eq!((bytes, count), (text.len(), 2));
    /// let line = mixed.layout_with_rooms(&text[..bytes], &[], &rooms[..count])?;
    /// assert_eq!(line.rooms(), [0, 17]);
    /// # Ok::<(), sumi_gfx::text::Error>(())
    /// ```
    pub fn first_line_with_rooms(
        &mut self,
        text: &str,
        from: usize,
        sets: &Sets,
        rooms: &Rooms,
        width: u32,
    ) -> Result<(usize, usize), Error> {
        let sets = &mut Reading::new(sets);
        self.pen.first_line(text, from, (sets, rooms), width)
    }
    /// As in [`Self::first_line_with_rooms`], for numbered references
    /// before a letter. Keep all the numbers with that first letter
    /// when they fit together, even if the rest of the word must wrap.
    pub fn first_line_with_references(
        &mut self,
        text: &str,
        from: usize,
        sets: &Sets,
        rooms: &Rooms,
        width: u32,
    ) -> Result<(usize, usize), Error> {
        let sets = &mut Reading::new(sets);
        self.pen.fit_line(text, from, (sets, rooms), width, true)
    }
    /// A line of a text. The sets count from its start.
    pub fn layout(&mut self, text: &str, sets: &Sets) -> Result<Line, Error> {
        self.layout_with_rooms(text, sets, &[])
    }
    /// Lay out one line, reserving space as in [`Self::first_line_with_rooms`].
    /// Offsets in both `sets` and `rooms` count from this line's first byte.
    /// [`Line::rooms`] gives the positions for drawing the inline content.
    pub fn layout_with_rooms(
        &mut self,
        text: &str,
        sets: &Sets,
        rooms: &Rooms,
    ) -> Result<Line, Error> {
        if text.len() > MAX_LINE {
            return Err(Error::TooLong);
        }
        if text.chars().any(char::is_control) {
            return Err(Error::Control);
        }
        self.pen.restart();
        let high = (self.baseline, self.height);
        set_line(text, &mut self.pen, (sets, rooms), high, self.scale)
    }
}
/// FIFO mask cache. A line holds neither cached data nor raster pointers.
#[derive(Default)]
pub struct Text {
    masks: BTreeMap<Key, Vec<u8>>,
    order: VecDeque<Key>,
    bytes: usize,
}
impl Text {
    pub fn usage(&self) -> (usize, usize) {
        (self.masks.len(), self.bytes)
    }
    fn coverage(&mut self, g: &Glyph, resources: Resources) -> Result<&[u8], Error> {
        let k = g.key;
        if !self.masks.contains_key(&k) {
            let n =
                g.w.checked_mul(g.h)
                    .filter(|n| *n <= MAX_BYTES)
                    .ok_or(Error::Mask)?;
            while self.bytes + n > MAX_BYTES || self.masks.len() >= MAX_GLYPHS {
                let old = self.order.pop_front().ok_or(Error::Mask)?;
                self.bytes -= self.masks.remove(&old).ok_or(Error::Mask)?.len();
            }
            let mask = match k.face {
                Source::Cjk { .. } => {
                    cjk::coverage(resources.ok_or(Error::Font)?.cjk, k.index, g.w, g.h)
                }
                _ => k.face.font(resources)?.coverage(k.index, k.px, g.w, g.h)?,
            };
            if mask.len() != n {
                return Err(Error::Mask);
            }
            self.bytes += n;
            self.order.push_back(k);
            self.masks.insert(k, mask);
        }
        Ok(&self.masks[&k])
    }
    /// The origin is the logical top left of the line box, before bearings.
    pub fn draw(
        &mut self,
        c: &mut Canvas<'_>,
        at: (i32, i32),
        line: &Line,
        tint: Color,
    ) -> Result<(), Error> {
        if line.scale != c.scale() {
            return Err(Error::Scale);
        }
        for g in &line.glyphs {
            let x = i64::from(at.0) * c.s + i64::from(g.x);
            let y = i64::from(at.1) * c.s + i64::from(g.y);
            if x >= c.clip.r
                || y >= c.clip.b
                || x + g.w as i64 <= c.clip.x
                || y + g.h as i64 <= c.clip.y
            {
                continue;
            }
            let origin = (
                i32::try_from(x).map_err(|_| Error::Mask)?,
                i32::try_from(y).map_err(|_| Error::Mask)?,
            );
            c.mask(
                origin,
                g.w as u32,
                g.h as u32,
                g.w,
                self.coverage(g, line.resources)?,
                tint,
            )
            .map_err(|_| Error::Mask)?;
        }
        Ok(())
    }
}
