//! Numbered marks in the text of a paragraph.
use super::{
    scrolling::{arabic, english},
    *,
};
use crate::{
    rich::Parts,
    selecting::Selected,
    semantics::{About, Names, Publisher, Whole},
};
use sumi_exchange::{
    Peer,
    semantics::{FOCUS, PRESS, Role, Surface, Synthetic},
};
use sumi_gfx::Color;
use unicode_segmentation::UnicodeSegmentation;

const TEXT: Id = 3;
const WINDOW: Surface = Surface {
    session: 1,
    generation: 2,
    window: 3,
};
type Spans = Vec<(Range<usize>, Style)>;

/// `{1:words}` is a mark with the number 1.
fn read(text: &str) -> (String, Spans) {
    let (mut plain, mut spans) = (String::new(), Spans::new());
    let mut rest = text;
    while let Some((before, more)) = rest.split_once('{') {
        let (number, more) = more.split_once(':').unwrap();
        let (words, more) = more.split_once('}').unwrap();
        plain += before;
        let start = plain.len();
        plain += words;
        spans.push((start..plain.len(), Style::Mark(number.parse().unwrap())));
        rest = more;
    }
    (plain + rest, spans)
}
fn window(text: &str, acts: bool) -> Tree {
    let (text, spans) = read(text);
    let mut t = Tree::new(1, Kind::Column).unwrap();
    t.add(1, Node::new(2, Kind::Scroll).grow(1)).unwrap();
    let text = Node::new(TEXT, Kind::Paragraph)
        .label("Answer")
        .text(text.as_str().into())
        .spans(spans.into());
    t.add(2, text.marks_act(acts)).unwrap();
    t
}
fn show(t: &mut Tree, wide: u32, scale: u8, s: &Snapshot) {
    t.layout(wide, 160, scale, s).unwrap();
    super::paint(t, s, scale, true);
}
/// The lines as they are drawn, with the numbers of the marks where they stand.
fn lines(t: &Tree) -> Vec<String> {
    let flow = t.flow(TEXT, t.nodes[&TEXT].rect.w);
    let line = |at: usize| {
        let mut line = flow.line(at);
        let numbers: Vec<_> = flow
            .marks_in(at)
            .into_iter()
            .filter(|its| its.1.is_some())
            .collect();
        for ((which, ..), (place, _)) in numbers.iter().zip(flow.rooms(at)).rev() {
            line.insert_str(place, &format!("({})", flow.marks()[*which].number))
        }
        line
    };
    (0..flow.len()).map(line).collect()
}
/// The pixels of a colour between two columns, in the first line.
fn count(t: &Tree, s: &Snapshot, scale: u8, color: u32, across: Range<i32>) -> usize {
    let px = super::paint(t, s, scale, true);
    let (scale, r) = (i32::from(scale), t.nodes[&TEXT].rect);
    let rows = r.y * scale..(r.y + t.nodes[&TEXT].line_height as i32) * scale;
    let columns = (r.x + across.start) * scale..(r.x + across.end) * scale;
    rows.flat_map(|y| columns.clone().map(move |x| (y * 301 * scale + x) as usize))
        .filter(|at| px[*at] & 0xffffff == color)
        .count()
}
fn seal(s: &Snapshot) -> u32 {
    Color::rgb(s.theme.seal).premultiplied() & 0xffffff
}
fn stops(t: &mut Tree, back: bool) -> Vec<Option<u16>> {
    let next = |_| {
        t.traverse(back);
        t.focused_mark().map(|mark| mark.number)
    };
    (0..4).map(next).collect()
}

#[test]
fn the_number_stands_before_the_words() {
    let s = english();
    for scale in [1, 2] {
        let mut plain = window("See Order 1042 now", false);
        show(&mut plain, 300, scale, &s);
        let mut t = window("See {7:Order 1042} now", false);
        show(&mut t, 300, scale, &s);
        assert_eq!(lines(&t), ["See (7)Order 1042 now"]);
        // Its words begin where they would without it, and that much further.
        let flow = t.flow(TEXT, 300);
        let line = t.line_now(TEXT, &flow, 0).unwrap();
        let before = line.across(4).div_ceil(scale.into()) as i32;
        let room = flow.marks_in(0)[0].1.unwrap() as i32;
        let words = before + room;
        assert!(room >= marks::BOX as i32);
        let of = |color, across| count(&t, &s, scale, color, across);
        assert!(of(seal(&s), before..words) > 100);
        assert_eq!(of(seal(&s), 0..before), 0);
        // Under the words is one line, over their whole width and no further.
        let wide = t.line_now(TEXT, &flow, 0).unwrap().across(14);
        let end = wide.div_ceil(scale.into()) as i32;
        let pixels = (end - words) as usize * 2 * usize::from(scale).pow(2);
        assert_eq!(of(seal(&s), words..end), pixels);
        assert_eq!(of(seal(&s), end..290), 0);
        // Each letter is as without the mark, before it at its place and behind it moved by the room. The line
        // is under them, and goes through none of the letters that stand on the same line.
        let [new, old] = [&t, &plain].map(|t| super::paint(t, &s, scale, true));
        let (from, room) = (line.across(4) as usize, room as usize * usize::from(scale));
        let high = t.nodes[&TEXT].line_height as usize * usize::from(scale);
        let mut under = Vec::new();
        let mut lowest = 0;
        for y in 0..high {
            let start = y * 301 * usize::from(scale);
            let [new, old] = [&new[start..], &old[start..]];
            assert_eq!(new[..from], old[..from]);
            let (words, plain) = (&new[from + room..][..100], &old[from..][..100]);
            if plain.iter().any(|px| *px != plain[99]) && words == plain {
                lowest = y
            }
            if words != plain {
                assert!(
                    words[..60].iter().all(|px| px & 0xffffff == seal(&s)),
                    "{y}"
                );
                under.push(y)
            }
        }
        assert_eq!(under.len(), 2 * usize::from(scale));
        // Between the box and the words it is not.
        let beside = new[under[0] * 301 * usize::from(scale) + from + room - 1];
        assert_ne!(beside & 0xffffff, seal(&s));
        assert!(under[0] > lowest + usize::from(scale), "{under:?} {lowest}")
    }
}
/// An invalid span does not give an empty paragraph anything to show.
#[test]
fn an_invalid_mark_leaves_an_empty_paragraph_out_of_the_description() {
    let s = english();
    for (spans, present) in [
        (vec![], false),
        (vec![(0..1, Style::Mark(1))], false),
        (vec![(0..1, Style::Mark(1)), (0..0, Style::Mark(2))], true),
    ] {
        let mut t = window("", true);
        let n = t.nodes.get_mut(&TEXT).unwrap();
        n.label = Default::default();
        n.spans = Some(spans.into());
        show(&mut t, 200, 1, &s);
        let mut p = Publisher::new(WINDOW);
        let d = p.publish(&t).unwrap();
        for role in [Role::Text, Role::Button] {
            assert_eq!(d.nodes.iter().any(|n| n.role == role), present, "{role:?}");
        }
        assert_eq!(t.has_stops(TEXT), present);
    }
}

#[test]
fn an_empty_range_shows_the_number() {
    let s = english();
    for (text, shown) in [
        ("See {7:} now", "See (7) now"),
        ("See {7:}", "See (7)"),
        ("{7:}", "(7)"),
        ("{7:}{8:}{9:Order}", "(7)(8)(9)Order"),
    ] {
        let mut t = window(text, true);
        show(&mut t, 300, 1, &s);
        assert_eq!(lines(&t), [shown]);
        assert!(count(&t, &s, 1, seal(&s), 0..290) > 100, "{text}");
        t.traverse(false);
        assert_eq!(t.focused_mark().map(|mark| mark.number), Some(7));
        let places = t.focused_mark_places().unwrap();
        assert_eq!(places.len(), 1, "{text}");
        assert!((17..30).contains(&places[0].w), "{text}: {places:?}");
        // The pointer finds each number at its own place.
        let at = |x: i32| t.mark_under(x, places[0].y + 3).map(|its| its.1.number);
        let found: Vec<_> = (0..300).filter_map(at).collect();
        let mut each = found.clone();
        each.dedup();
        let numbers: Vec<_> = t.text_marks_of(TEXT).iter().map(|its| its.number).collect();
        assert_eq!(each, numbers, "{text}")
    }
}
/// At each width: a number is on the line of the first letter behind it, or of the one before it if it stands
/// alone behind a word, and never at the end of a line while its words are in the next one.
#[test]
fn a_mark_is_not_cut_from_its_word() {
    let s = english();
    let text = "Two orders: {1:North Paper} and {2:Studio Ink} are not paid{3:}, see also {4:} at the end {5:}";
    let mut wrapped = 0;
    for wide in 60..300 {
        let mut t = window(text, false);
        show(&mut t, wide, 1, &s);
        let lines = lines(&t);
        let all = lines.join("\n");
        wrapped += usize::from(lines.len() > 3);
        for apart in ["(1)\n", "(2)\n", "(3)\n", "\n(3)", "\n(5)"] {
            assert!(!all.contains(apart), "{wide}: {all}")
        }
        // Nothing is wider than its place.
        let flow = t.flow(TEXT, t.nodes[&TEXT].rect.w);
        for at in 0..flow.len() {
            let line = t.line_now(TEXT, &flow, at).unwrap();
            let end = line.marks.iter().filter_map(|its| its.number_end());
            let end = end.max().unwrap_or(0);
            assert!(end <= t.nodes[&TEXT].rect.w as i32, "{wide}: {all}")
        }
    }
    assert!(wrapped > 100)
}
#[test]
fn a_missing_paragraph_has_neither_letters_nor_marks() {
    let mut t = window("{1:Shop}", true);
    show(&mut t, 200, 1, &english());
    assert!(t.mark_at(TEXT, 5, 5).is_some());
    t.remove(TEXT).unwrap();
    show(&mut t, 200, 1, &english());
    assert!(t.text_at(TEXT, 5, 5).is_none());
    assert!(t.mark_at(TEXT, 5, 5).is_none());
}

/// A range may start in the gap before the word. Trimming a line must
/// not leave a number standing on the line before its first letter.
#[test]
fn the_number_follows_the_spaces_before_its_word() {
    let s = english();
    for scale in [1, 2] {
        for gap in [" ", "   ", "\t", "\r\n", "\u{2003}"] {
            let text = format!("See{gap}X");
            let mut t = window(&text, true);
            t.nodes.get_mut(&TEXT).unwrap().spans = Some([(3..text.len(), Style::Mark(1))].into());
            show(&mut t, 46, scale, &s);
            let visible = lines(&t);
            assert_eq!(
                visible.last().unwrap(),
                "(1)X",
                "{scale} {gap:?} {visible:?}"
            );
            t.focus(TEXT).unwrap();
            t.select_text(TEXT);
            assert_eq!(t.selection(TEXT), Some(text.as_str()));
        }
        let mut t = window("See X", true);
        let spans = [
            (3..5, Style::Mark(1)),
            (3..3, Style::Mark(2)),
            (4..5, Style::Mark(3)),
        ];
        t.nodes.get_mut(&TEXT).unwrap().spans = Some(spans.into());
        show(&mut t, 80, scale, &s);
        assert_eq!(lines(&t).last().unwrap(), "(1)(2)(3)X");
    }
}

/// Nonempty ranges with the same first letter stay together even
/// when only that letter fits with both numbers on the next line.
#[test]
fn two_references_stay_with_their_first_letter() {
    let s = english();
    for scale in [1, 2] {
        for style in [None, Some(Style::Block), Some(Style::Code)] {
            let mut t = window("abcXY", true);
            let mut spans: Spans = style.into_iter().map(|style| (0..5, style)).collect();
            spans.extend([(3..4, Style::Mark(1)), (3..4, Style::Mark(2))]);
            t.nodes.get_mut(&TEXT).unwrap().spans = Some(spans.into());
            let wide = if style == Some(Style::Block) { 58 } else { 54 };
            show(&mut t, wide, scale, &s);
            let seen = lines(&t);
            assert!(
                seen.iter().any(|line| line.starts_with("(1)(2)X")),
                "{style:?} {scale} {seen:?}"
            );
        }
    }
}

#[test]
fn marks_are_described() {
    let s = english();
    let mut t = window("Not paid:\n{1:Order 1042}\n{2:}, too.", true);
    show(&mut t, 300, 1, &s);
    let mut p = Publisher::new(WINDOW);
    let told = p.publish(&t).unwrap().clone();
    let text = told.nodes.iter().find(|n| n.role == Role::Text).unwrap();
    // The text has no number in it.
    assert_eq!(text.value.as_deref(), Some("Not paid:\nOrder 1042\n, too."));
    let marks: Vec<_> = told
        .nodes
        .iter()
        .filter(|n| n.parent == Some(text.id))
        .collect();
    let what = marks
        .iter()
        .map(|n| (n.role, &*n.label, n.value.as_deref(), n.actions));
    let button = |label, value| (Role::Button, label, value, FOCUS | PRESS);
    assert_eq!(
        what.collect::<Vec<_>>(),
        [button("Order 1042", Some("1")), button("2", None)]
    );
    // The middle of each is on it.
    for (n, number) in marks.iter().zip([1, 2]) {
        let r = n.bounds.unwrap();
        let (x, y) = ((r.x + r.w / 2) as i32, (r.y + r.h / 2) as i32);
        assert_eq!(t.mark_under(x, y).unwrap().1.number, number)
    }
    // A reader can give it the focus and press it.
    let mut act = |t: &mut Tree, action| {
        let request = told.request(marks[1].id, action).unwrap();
        let caller = Peer {
            session: 1,
            uid: 0,
            app: 2,
            pid: 3,
        };
        p.receive(t, Synthetic { caller, request })
    };
    assert_eq!(act(&mut t, FOCUS), Ok(None));
    assert_eq!(t.focused_mark().map(|mark| mark.number), Some(2));
    let pressed = act(&mut t, PRESS).unwrap();
    assert!(matches!(pressed, Some(semantics::Pressed::Mark(TEXT, mark)) if mark.number == 2));
    // Another number is another content, and scrolling is none.
    let mut names = Names::default();
    let mut revision = |t: &Tree| {
        let told = t.describe(
            &mut names,
            WINDOW,
            |_| About::default(),
            |_| Whole::default(),
        );
        told.unwrap().revision
    };
    let first = revision(&t);
    let next = |t: &Tree, text| {
        let mut new = window(text, true);
        new.retain_controls(t);
        new.layout(300, 160, 1, &s).unwrap();
        new
    };
    let same = next(&t, "Not paid:\n{1:Order 1042}\n{2:}, too.");
    assert_eq!(revision(&same), first);
    let other = next(&t, "Not paid:\n{3:Order 1042}\n{2:}, too.");
    assert_eq!(revision(&other), first + 1);
    // Without anybody to press them for they are only a look.
    let mut drawn = window("{1:Order 1042}", false);
    show(&mut drawn, 300, 1, &s);
    let told = Publisher::new(WINDOW).publish(&drawn).unwrap().clone();
    assert!(told.nodes.iter().all(|n| n.role != Role::Button))
}
#[test]
fn tab_stops_at_each_mark_also_out_of_view() {
    let s = english();
    let long = format!(
        "{{1:North}}\n{}{{2:Paper}} and {{3:Ink}}",
        "a line\n".repeat(40)
    );
    let mut t = window(&long, true);
    show(&mut t, 300, 1, &s);
    // The area and the text can be scrolled with keys, so they are stops too.
    t.focus(TEXT).unwrap();
    assert_eq!(stops(&mut t, false)[..3], [Some(1), Some(2), Some(3)]);
    t.focus(TEXT).unwrap();
    t.layout(300, 160, 1, &s).unwrap();
    for number in 1..=3 {
        t.traverse(false);
        t.layout(300, 160, 1, &s).unwrap();
        let places = t.focused_mark_places().unwrap();
        assert_eq!(places.len(), 1, "{number} is in view");
        assert_eq!(places[0].h, t.nodes[&TEXT].line_height)
    }
    for number in [Some(2), Some(1), None] {
        t.traverse(true);
        assert_eq!(t.focused_mark().map(|mark| mark.number), number);
        assert_eq!(t.focused(), Some(TEXT))
    }
    // From the area around it Tab comes to the text itself first, as the keys scroll that.
    t.focus(2).unwrap();
    t.traverse(false);
    assert_eq!((t.focused(), t.focused_mark()), (Some(TEXT), None));
    // In a short one only the marks are.
    let mut t = window("{1:North} and {2:Paper}", true);
    show(&mut t, 300, 1, &s);
    assert_eq!(stops(&mut t, false), [Some(1), Some(2), Some(1), Some(2)]);
    assert_eq!(stops(&mut t, true), [Some(1), Some(2), Some(1), Some(2)]);
    let mut t = window("{1:North} and {2:Paper}", false);
    show(&mut t, 300, 1, &s);
    assert_eq!(t.traverse(false), None)
}
/// The focus stays on the same mark while more text comes, and goes with it.
#[test]
fn the_focus_stays_on_its_mark() {
    let s = english();
    let mut t = window("{1:North} and {2:Paper}", true);
    show(&mut t, 300, 1, &s);
    t.traverse(false);
    t.traverse(false);
    let next = |old: &mut Tree, text| {
        let mut t = window(text, true);
        t.retain_controls(old);
        t.adopt(old);
        show(&mut t, 300, 1, &s);
        t
    };
    let number = |t: &Tree| t.focused_mark().map(|mark| mark.number);
    let mut t = next(&mut t, "{1:North} and {2:Paper} and {3:Ink}");
    assert_eq!(number(&t), Some(2));
    let mut t = next(&mut t, "{1:North} and {4:Paper}");
    assert_eq!((number(&t), t.focused()), (None, Some(TEXT)));
    // With an arrow the keys go on in the text, from the mark.
    t.traverse(false);
    t.traverse(false);
    assert!(t.select_by(Toward::Right, true));
    assert_eq!((number(&t), t.selection(TEXT)), (None, Some("P")))
}
/// More text at the end gives the same lines as all of it at once.
#[test]
fn marks_in_a_growing_text_are_as_in_a_new_one() {
    let s = english();
    let whole =
        "One {1:North Paper} and two {2:}, then\n{3:Studio Ink} and {4:more} of it {5:} ".repeat(3);
    let (text, spans) = read(&whole);
    let tree = |to: usize, marks: bool| {
        let spans: Spans = spans
            .iter()
            .filter(|(range, _)| marks && range.end <= to)
            .cloned()
            .collect();
        let mut t = Tree::new(1, Kind::Column).unwrap();
        let node = Node::new(TEXT, Kind::Paragraph).text(text[..to].into());
        t.add(1, node.spans(spans.into())).unwrap();
        t
    };
    for wide in [70, 120, 200] {
        let mut old = tree(0, true);
        let all = (0..=text.len()).map(|to| (to, true));
        // At the end the marks go away again.
        for (to, marks) in all.chain([(text.len(), false)]) {
            let mut t = tree(to, marks);
            t.retain_controls(&old);
            t.adopt(&mut old);
            show(&mut t, wide, 1, &s);
            let mut new = tree(to, marks);
            show(&mut new, wide, 1, &s);
            assert_eq!(lines(&t), lines(&new), "{wide} {to}");
            old = t
        }
    }
}
/// The number is in the line, so all that is found by the pointer moves with it.
#[test]
fn a_letter_behind_a_number_is_found_where_it_is_drawn() {
    for s in [english(), arabic()] {
        let mut t = window("See {7:Order} now {8:}", true);
        show(&mut t, 300, 1, &s);
        let flow = t.flow(TEXT, 300);
        let line = t.line_now(TEXT, &flow, 0).unwrap();
        let y = line.y + 3;
        for (at, _) in "See Order now".char_indices() {
            let across = |at| line.x + line.across(at) as i32;
            let on = t.text_at(TEXT, across(at + 1) - 1, y).unwrap();
            assert!(on.is_over(at), "{at}")
        }
        // Behind the last number is no letter.
        let end = line.x + line.marks[1].number_end().unwrap() - 1;
        assert_eq!(t.mark_at(TEXT, end, y).unwrap().number, 8);
        let on = t.text_at(TEXT, end, y).unwrap();
        assert!((0..20).all(|at| !on.is_over(at)));
        // A click there gives the focus to the text, and all of it can be selected.
        t.select_text(TEXT);
        assert_eq!(t.selection(TEXT), Some("See Order now "))
    }
}
/// The words of a mark over some lines have a line under them in each, and the number only in the first.
#[test]
fn a_mark_goes_on_in_the_next_line() {
    let s = english();
    let mut t = window(
        "See {7:the order from North Paper and Studio Ink} now",
        true,
    );
    show(&mut t, 100, 1, &s);
    t.traverse(false);
    let places = t.focused_mark_places().unwrap();
    assert!(places.len() > 2, "{places:?}");
    for r in &places {
        let found = t.mark_under(r.x + r.w as i32 / 2, r.y + 2);
        assert_eq!(found.unwrap().1.number, 7)
    }
    let r = places.last().unwrap();
    assert!(t.mark_under(r.x + r.w as i32 + 2, r.y + 2).is_none())
}
/// Ranges come from outside, so one can be in another. Its words are for the inner one.
#[test]
fn of_a_mark_in_another_the_inner_one_is_found() {
    let s = english();
    let mut t = window("{1:Order 1042 now}", true);
    let spans = [(0..14, Style::Mark(1)), (6..10, Style::Mark(2))];
    t.nodes.get_mut(&TEXT).unwrap().spans = Some(spans.into());
    show(&mut t, 300, 1, &s);
    let flow = t.flow(TEXT, 300);
    let line = t.line_now(TEXT, &flow, 0).unwrap();
    for (at, number) in [(0, 1), (7, 2), (12, 1)] {
        let x = line.x + line.across(at) as i32 + 2;
        assert_eq!(t.mark_at(TEXT, x, line.y + 3).unwrap().number, number)
    }
}
/// Two marks with the same number at the same place are two all the same.
#[test]
fn marks_that_look_the_same_are_two() {
    let s = english();
    for text in ["Paid{1:}{1:}{1:}", "Paid{1:}{2:}{1:} now"] {
        let mut t = window(text, true);
        show(&mut t, 300, 1, &s);
        let place = |t: &Tree| Some(t.focused_mark_places()?[0].x);
        let there: Vec<_> = (0..3)
            .map(|_| {
                t.traverse(false);
                place(&t).unwrap()
            })
            .collect();
        assert!(there.is_sorted_by(|a, b| a < b), "{text}: {there:?}");
        // Only one is described as the one with the focus.
        let told = Publisher::new(WINDOW).publish(&t).unwrap().clone();
        let marks = told.nodes.iter().filter(|n| n.role == Role::Button);
        assert_eq!(
            marks.map(|n| n.focused).collect::<Vec<_>>(),
            [false, false, true]
        );
        for x in [there[1], there[0]] {
            t.traverse(true);
            assert_eq!(place(&t), Some(x))
        }
        let y = t.nodes[&TEXT].rect.y + 3;
        let on = |x: i32| t.mark_under(x + 5, y).unwrap().1;
        assert_ne!(on(there[0]), on(there[2]));
        assert_eq!(on(there[0]), *t.focused_mark().unwrap())
    }
}
#[test]
fn a_number_behind_the_last_line_break_is_drawn() {
    let s = english();
    for (text, shown) in [
        ("Sources:\n{1:}", &["Sources:", "(1)"][..]),
        ("Sources:\n{1:}{2:}", &["Sources:", "(1)(2)"]),
        ("Sources:\n{1:}\n{2:}", &["Sources:", "(1)", "(2)"]),
        ("Sources:\r\n{1:}", &["Sources:", "(1)"]),
        ("{1:}\n", &["(1)"]),
        ("\n{1:}", &["", "(1)"]),
    ] {
        let mut t = window(text, true);
        show(&mut t, 300, 1, &s);
        assert_eq!(lines(&t), shown, "{text:?}");
        for _ in t.text_marks_of(TEXT) {
            t.traverse(false);
            assert_eq!(t.focused_mark_places().unwrap().len(), 1, "{text:?}")
        }
        let high = shown.len() as u32 * t.nodes[&TEXT].line_height;
        assert_eq!(t.nodes[&TEXT].rect.h, high, "{text:?}")
    }
}
/// The button that used to be here cannot claim the release.
#[test]
fn a_disabled_mark_still_occupies_its_place() {
    let mut t = window("{1:Shop}", true);
    t.enable(TEXT, false).unwrap();
    show(&mut t, 200, 1, &english());
    let was = Rect::new(0, 0, 180, 40);
    assert!(!t.ends_click(2, None, was, 5, 5));
    assert!(t.ends_click(2, None, was, 150, 5));
}

/// A clip may hide the outer number or all but the inner words.
/// Every button still names a place which presses that very mark.
#[test]
fn the_part_in_view_belongs_to_the_button_it_describes() {
    let s = english();
    for scale in [1, 2] {
        let mut t = window("See Paper", true);
        let spans = [(0..9, Style::Mark(7)), (4..9, Style::Mark(8))];
        t.nodes.get_mut(&TEXT).unwrap().spans = Some(spans.into());
        t.layout(150, 160, scale, &s).unwrap();
        let full = t.nodes[&TEXT].clip;
        for left in (0..110).step_by(5) {
            let view = Rect::new(left, full.y, 38, full.h);
            t.nodes.get_mut(&TEXT).unwrap().clip = view;
            let mut shown = BTreeSet::new();
            for x in left..left + 38 {
                if let Some((_, mark)) = t.mark_under(x, full.y) {
                    shown.insert(mark.number);
                }
            }
            let mut p = Publisher::new(WINDOW);
            let d = p.publish(&t).unwrap();
            let mut told = BTreeSet::new();
            for b in d.nodes.iter().filter(|n| n.role == Role::Button) {
                let r = b.bounds.unwrap();
                let number = b.value.as_ref().unwrap_or(&b.label).parse::<u16>().unwrap();
                told.insert(number);
                let x = (r.x + r.w / 2) as i32;
                let y = (r.y + r.h / 2) as i32;
                assert_eq!(t.mark_under(x, y).unwrap().1.number, number);
            }
            assert_eq!(shown, told, "left {left}, scale {scale}");
        }
    }
}
/// The frame around the last mark has to go.
#[test]
fn tab_from_mark_to_mark_draws_the_text_again() {
    let s = english();
    let mut t = window("{1:North} and\n{2:Paper}", true);
    show(&mut t, 300, 1, &s);
    t.traverse(false);
    let old = t.focused_mark_places().unwrap()[0];
    show(&mut t, 300, 1, &s);
    t.take_damage();
    t.traverse(false);
    let new = t.focused_mark_places().unwrap()[0];
    let damage = t.take_damage().expect("nothing is drawn again");
    for place in [old, new] {
        assert!(contains(damage, place.x, place.y), "{damage:?} {place:?}");
        let (x, y) = (place.x + place.w as i32 - 1, place.y + place.h as i32 - 1);
        assert!(contains(damage, x, y), "{damage:?} {place:?}")
    }
}
/// A line of numbers alone can be read. So of a line that is cut nothing is shown beside it.
#[test]
fn a_line_of_a_number_is_a_line_with_letters() {
    let s = english();
    let mut t = window("{1:}\nPaper", true);
    let high = {
        show(&mut t, 300, 1, &s);
        t.nodes[&TEXT].line_height
    };
    t.layout(300, high + high / 2, 1, &s).unwrap();
    let wide = t.nodes[&TEXT].rect.w;
    assert_eq!(t.lines_in_view(TEXT, &t.flow(TEXT, wide)), 0..1)
}
/// A press goes by the last two pictures if one was dropped. Where they differ it counts for nothing.
#[test]
fn a_line_with_another_mark_is_another_line() {
    let s = english();
    let seen = |text: &str| {
        let mut t = window(text, true);
        show(&mut t, 300, 1, &s);
        (t.text_seen(TEXT).unwrap(), t.nodes[&TEXT].rect)
    };
    let (one, at) = seen("{1:North} and");
    let there = |other: &str| {
        one.both(&seen(other).0)
            .line_under(at.x + 3, at.y + 3)
            .is_some()
    };
    assert!(there("{1:North} and"));
    assert!(!there("{2:North} and"))
}
/// More numbers than a line has room for go on in the next ones. The last one stays with the word behind it.
#[test]
fn many_numbers_at_one_place_wrap() {
    let s = english();
    for (before, behind) in [
        ("", ""),
        ("Paid", ""),
        ("Paid ", "now"),
        ("Paid", " now"),
        ("a\n", ""),
        ("", "now"),
    ] {
        for wide in [40, 90, 200] {
            let many: String = (1..=60).map(|n| format!("{{{n}:}}")).collect();
            let mut t = window(&format!("{before}{many}{behind}"), true);
            show(&mut t, wide, 1, &s);
            let lines = lines(&t);
            let all = lines.concat().replace(' ', "");
            let numbers: String = (1..=60).map(|n| format!("({n})")).collect();
            assert_eq!(
                all,
                format!("{}{numbers}{behind}", before.trim()).replace(' ', "")
            );
            if behind == "now" {
                // In the smallest place not even the word has room beside it.
                let last = if wide == 40 { "(60)n" } else { "(60)now" };
                assert!(lines.iter().any(|line| line.ends_with(last)), "{lines:?}")
            }
            let flow = t.flow(TEXT, t.nodes[&TEXT].rect.w);
            for at in 0..flow.len() {
                let line = t.line_now(TEXT, &flow, at).unwrap();
                let end = line.marks.iter().filter_map(|its| its.number_end()).max();
                assert!(
                    end <= Some(t.nodes[&TEXT].rect.w as i32),
                    "{wide}: {lines:?}"
                )
            }
            // Each is found, and Tab brings each into view.
            t.focus(TEXT).unwrap();
            for number in 1..=60 {
                t.traverse(false);
                if t.focused_mark().is_none() {
                    t.traverse(false);
                }
                t.layout(wide, 160, 1, &s).unwrap();
                assert_eq!(t.focused_mark().map(|its| its.number), Some(number));
                let places = t.focused_mark_places().unwrap();
                assert_eq!(places.len(), 1, "{number}");
                let under = t.mark_under(places[0].x + 4, places[0].y + 4);
                assert_eq!(under.unwrap().1.number, number)
            }
        }
    }
}
/// The keys go over lines of numbers, which are all at one place of the text.
#[test]
fn up_and_down_go_over_lines_of_numbers() {
    let s = english();
    let many: String = (1..=60).map(|n| format!("{{{n}:}}")).collect();
    let mut t = window(&format!("Paid\nNorth{many}now\nPaper"), true);
    show(&mut t, 90, 1, &s);
    t.focus(TEXT).unwrap();
    t.select_by(Toward::Left, false);
    let caret = |t: &Tree| t.nodes[&TEXT].selected.unwrap().range().start;
    for to in [Toward::Down, Toward::Up] {
        for _ in 0..8 {
            t.select_by(to, false);
            t.layout(90, 160, 1, &s).unwrap();
        }
        if to == Toward::Down {
            assert!(caret(&t) >= 14, "{}", caret(&t))
        } else {
            assert!(caret(&t) < 5, "{}", caret(&t))
        }
    }
}
/// A range can begin between a letter and its accent. The number is behind both.
#[test]
fn a_number_in_a_letter_is_behind_it() {
    let s = english();
    let mut t = window("Cafe{1:}\u{301} now", true);
    show(&mut t, 300, 1, &s);
    let flow = t.flow(TEXT, 300);
    let line = t.line_now(TEXT, &flow, 0).unwrap();
    let start = line.marks[0].number_end().unwrap() - marks::BOX as i32;
    assert!(start >= line.across(6) as i32, "{start}");
    let on = t.text_at(TEXT, line.x + start + 5, line.y + 3).unwrap();
    assert!((0..12).all(|at| !on.is_over(at)) || on.is_over(6));
    assert!(count(&t, &s, 1, seal(&s), start..start + 17) > 100)
}
/// Marks at any place, in each other and beside each other, in a text that comes in pieces.
#[test]
fn any_marks_in_a_growing_text_are_as_in_a_new_one() {
    let s = english();
    let mut dice = 11u64;
    let mut below = |n: usize| {
        dice ^= dice << 13;
        dice ^= dice >> 7;
        dice ^= dice << 17;
        (dice % n as u64) as usize
    };
    let parts = [
        "a",
        "word ",
        "\n",
        " ",
        "long-word",
        "e\u{301}",
        "- ",
        "https://a.b/c/d ",
        "\t",
    ];
    for _ in 0..60 {
        let wide = 40 + below(160) as u32;
        let (mut text, mut spans) = (String::new(), Spans::new());
        let mut old: Option<Tree> = None;
        for _ in 0..12 {
            let start = text.len();
            for _ in 0..below(4) {
                text += parts[below(parts.len())]
            }
            let end = text.len();
            for _ in 0..[0, 1, 2, 30][below(4)] {
                let mark = Style::Mark(below(12) as u16);
                let range = if below(3) == 0 { start..end } else { end..end };
                spans.push((range, mark))
            }
            if below(4) == 0 {
                spans.push((
                    start..end,
                    [Style::Item, Style::Code, Style::Block][below(3)],
                ))
            }
            spans.sort_by_key(|(range, _)| (range.start, std::cmp::Reverse(range.end)));
            let make = || {
                let mut t = Tree::new(1, Kind::Column).unwrap();
                let node = Node::new(TEXT, Kind::Paragraph).text(text.as_str().into());
                t.add(1, node.spans(spans.clone().into()).marks_act(true))
                    .unwrap();
                t
            };
            let mut t = make();
            if let Some(old) = &mut old {
                t.retain_controls(old);
                t.adopt(old)
            }
            show(&mut t, wide, 1, &s);
            let mut new = make();
            show(&mut new, wide, 1, &s);
            assert_eq!(lines(&t), lines(&new), "{wide} {text:?} {spans:?}");
            // Each number is drawn once.
            let flow = new.flow(TEXT, new.nodes[&TEXT].rect.w);
            let drawn = (0..flow.len()).flat_map(|at| flow.marks_in(at));
            let mut drawn: Vec<_> = drawn
                .filter(|its| its.1.is_some())
                .map(|its| its.0)
                .collect();
            drawn.sort();
            assert_eq!(
                drawn,
                (0..flow.marks().len()).collect::<Vec<_>>(),
                "{wide} {text:?} {spans:?}"
            );
            old = Some(t)
        }
    }
}
/// Another piece of an answer measures no number again.
#[test]
fn a_number_is_measured_once() {
    let s = english();
    let text = "{1:North} and {2:Paper}\n".repeat(20);
    let mut old = window(&text, true);
    old.layout(300, 160, 1, &s).unwrap();
    let first = old.take_work().measured;
    let mut plain = window(&text.replace("{2:", "{1:"), true);
    plain.layout(300, 160, 1, &s).unwrap();
    assert_eq!(first, plain.take_work().measured + 1);
    let mut t = window(&(text + "{1:and} more"), true);
    t.retain_controls(&old);
    t.adopt(&mut old);
    t.layout(300, 160, 1, &s).unwrap();
    assert!(t.take_work().measured <= 6)
}
/// The numbers at the start of an item go on under its words, and the sign is there once.
#[test]
fn an_item_with_many_numbers_has_one_sign() {
    let s = english();
    let mut t = window("Paid", true);
    let mut spans: Spans = vec![(0..4, Style::Item)];
    spans.extend((1..=20).map(|number| (0..0, Style::Mark(number))));
    t.nodes.get_mut(&TEXT).unwrap().spans = Some(spans.into());
    show(&mut t, 120, 1, &s);
    let flow = t.flow(TEXT, t.nodes[&TEXT].rect.w);
    assert!(flow.len() > 3);
    let signs: Vec<_> = (0..flow.len()).map(|at| flow.sign(at).is_some()).collect();
    assert_eq!(signs.iter().filter(|sign| **sign).count(), 1);
    assert!(signs[0]);
    let first = flow.indent_of(0);
    assert!(first > 0 && (1..flow.len()).all(|at| flow.indent_of(at) == first))
}
/// One mark is in another. Behind the inner one the outer one goes on, also in the next lines.
#[test]
fn a_mark_around_another_goes_on_behind_it() {
    let s = english();
    let mut t = window(
        "{1:See the order from North Paper and Studio Ink} now",
        true,
    );
    let spans = [(0..45, Style::Mark(1)), (4..7, Style::Mark(2))];
    t.nodes.get_mut(&TEXT).unwrap().spans = Some(spans.into());
    show(&mut t, 100, 1, &s);
    t.traverse(false);
    let places = t.focused_mark_places().unwrap();
    assert!(places.len() > 2);
    let last = places.last().unwrap();
    assert_eq!(t.mark_under(last.x + 2, last.y + 3).unwrap().1.number, 1)
}
/// The app gives other marks for the same text. Where one of many at a place changes, all behind it move.
#[test]
fn another_number_among_many_moves_the_others() {
    let s = english();
    for behind in ["", "now"] {
        let make = |number: u16| {
            let many = (1..=60).map(|n| format!("{{{}:}}", if n == 5 { number } else { n }));
            window(&format!("Paid{}{behind}", many.collect::<String>()), true)
        };
        let mut old = make(5);
        show(&mut old, 90, 1, &s);
        let mut t = make(50_000);
        t.retain_controls(&old);
        t.adopt(&mut old);
        show(&mut t, 90, 1, &s);
        let mut new = make(50_000);
        show(&mut new, 90, 1, &s);
        assert_eq!(lines(&t), lines(&new))
    }
}
/// The text with these marks as it comes in the place of the old one, and with nothing before it.
fn grown(
    old: Option<Tree>,
    text: &str,
    spans: &Spans,
    wide: u32,
    s: &Snapshot,
) -> Result<Tree, String> {
    let make = || {
        let mut t = window("", true);
        let node = t.nodes.get_mut(&TEXT).unwrap();
        node.text = Some(text.into());
        node.spans = Some(spans.clone().into());
        t
    };
    let [mut t, mut new] = [make(), make()];
    if let Some(mut old) = old {
        t.retain_controls(&old);
        t.adopt(&mut old)
    }
    show(&mut t, wide, 1, s);
    show(&mut new, wide, 1, s);
    let [is, should] = [&t, &new].map(lines);
    if is != should {
        return Err(format!("{is:?} for {should:?}"));
    }
    // Each number is there once, and its place is in the line that it stands in.
    let flow = t.flow(TEXT, t.nodes[&TEXT].rect.w);
    let mut all = Vec::new();
    for at in 0..flow.len() {
        let bytes = flow.bytes(at).0;
        for (which, room, words) in flow.marks_in(at) {
            if room.is_some() {
                all.push(which);
                let start = flow.marks()[which].words.start;
                if words.start != start || !(bytes.start..=bytes.end).contains(&start) {
                    return Err(format!("{start} in {bytes:?}"));
                }
            }
        }
    }
    if all != (0..flow.marks().len()).collect::<Vec<_>>() {
        return Err(format!("{all:?}"));
    }
    Ok(t)
}
/// A letter can still grow when a number stands behind it already. The number goes behind all of it.
#[test]
fn numbers_in_a_letter_that_grows_are_as_in_a_new_text() {
    for s in [english(), arabic()] {
        for wide in 30..80 {
            let spans: Spans = (1..=3).map(|n| (4..4, Style::Mark(n))).collect();
            let mut old = None;
            for text in ["Cafe", "Cafe\u{301}", "Cafe\u{301} and more words"] {
                let t = grown(old, text, &spans, wide, &s);
                old = Some(t.unwrap_or_else(|e| panic!("{wide} {text:?}: {e}")))
            }
        }
        // A mark at each byte, and what is around it in pieces.
        for text in [
            "Cafe\u{301}\u{302} de\u{301} e\u{301}\u{301}",
            "a \u{1}\u{301} b\t\u{301}\r\n\u{301}c\r\u{301}",
            "👩\u{200d}👩 🇫🇷🇫🇷 日\u{301}",
        ] {
            let places: Vec<_> = (0..=text.len())
                .filter(|at| text.is_char_boundary(*at))
                .collect();
            for wide in [30, 40, 55, 70, 100, 200] {
                let mut old = None;
                for to in &places {
                    let spans = places.iter().take_while(|at| *at <= to);
                    let spans = spans
                        .map(|at| (*at..*at, Style::Mark(*at as u16)))
                        .collect();
                    let t = grown(old, &text[..*to], &spans, wide, &s);
                    old = Some(t.unwrap_or_else(|e| panic!("{wide} {:?}: {e}", &text[..*to])))
                }
            }
        }
    }
}
/// A letter ends where what is drawn for it does, whatever it is drawn from.
#[test]
fn a_mark_begins_and_ends_between_letters() {
    for (text, places) in [
        ("e\u{301}x", &[(0, 0), (1, 3), (3, 3), (4, 4)][..]),
        ("a\r\nb", &[(1, 1), (2, 3), (3, 3)]),
        // The first one shows as a letter that takes the accent, and so does the tab.
        ("\u{1}\u{301}x", &[(0, 0), (1, 3), (3, 3)]),
        ("a\t\u{301}x", &[(1, 1), (2, 4)]),
        ("🇫🇷🇫🇷🇫🇷", &[(4, 8), (8, 8), (12, 16), (20, 24), (24, 24)]),
        ("👩\u{200d}👩", &[(4, 11), (7, 11)]),
    ] {
        for (at, to) in places {
            let spans = [(*at..*at, Style::Mark(1))];
            let parts = Parts::new(text, text.len(), &spans);
            assert_eq!(parts.marks()[0].words, *to..*to, "{text:?} {at}")
        }
        let marks = places.iter().map(|its| (its.0..its.0, Style::Mark(1)));
        let marks: Spans = marks.collect();
        let parts = Parts::new(text, text.len(), &marks);
        let all: Vec<_> = parts.marks().iter().map(|its| its.words.start).collect();
        assert_eq!(all, places.iter().map(|its| its.1).collect::<Vec<_>>());
        // Those that are at one place now are still different ones.
        for (at, mark) in parts.marks().iter().enumerate() {
            assert!(!parts.marks()[..at].contains(mark), "{text:?}")
        }
    }
    // Only the accent of a letter has nothing to show under it.
    let parts = Parts::new("e\u{301}x", 4, &[(1..3, Style::Mark(1))]);
    assert_eq!(parts.marks()[0].words, 3..3)
}
/// A letter can be longer than a line may be. Then it goes on in the next one, and the number is behind all of it.
#[test]
fn a_mark_in_a_letter_over_some_lines_is_at_its_end() {
    let s = english();
    let text = format!("ae{} b", "\u{301}".repeat(6000));
    let mut old = None;
    for to in [2, 4000, 8190, 8194, 12_002, text.len()] {
        let marks = (0..=to).step_by(1000).chain([to]);
        let spans = marks.map(|at| (at..at, Style::Mark(1))).collect();
        let t = grown(old, &text[..to], &spans, 60, &s);
        old = Some(t.unwrap_or_else(|e| panic!("{to}: {e}")))
    }
}
/// With an arrow the keys go on behind the letter, also if it has grown since the mark got the focus.
#[test]
fn a_mark_keeps_the_focus_when_its_letter_grows() {
    let s = english();
    let spans: Spans = vec![(4..4, Style::Mark(1))];
    let old = grown(None, "Cafe", &spans, 300, &s);
    let mut old = old.unwrap();
    old.traverse(false);
    assert!(old.focused_mark().is_some());
    let mut t = grown(Some(old), "Cafe\u{301} now", &spans, 300, &s).unwrap();
    assert_eq!(t.focused_mark().map(|mark| mark.number), Some(1));
    assert!(t.select_by(Toward::Right, true));
    assert_eq!(t.selection(TEXT), Some(" "))
}
/// Presses a key again and again. Each press moves on, until the first or the last line has the caret.
fn presses(t: &mut Tree, key: Toward, wide: u32, s: &Snapshot) -> Result<(), String> {
    let now = |t: &Tree| t.nodes[&TEXT].selected.unwrap();
    // If the caret is out of view, the first press only brings it back.
    let flow = t.flow(TEXT, t.nodes[&TEXT].rect.w);
    let seen = t.lines_in_view(TEXT, &flow);
    let is_seen = |its: Selected| {
        let mut lines = flow.with_numbers(its.line(&flow));
        lines.any(|line| seen.contains(&line))
    };
    if !t.nodes[&TEXT].selected.is_some_and(is_seen) {
        t.select_by(key, false);
        if !is_seen(now(t)) {
            return Err(format!("{key:?}: {:?} is out of {seen:?}", now(t)));
        }
    }
    let up = matches!(key, Toward::Up | Toward::PageUp);
    let most = t.flow(TEXT, t.nodes[&TEXT].rect.w).len() + 2;
    for _ in 0..most {
        let old = now(t);
        t.select_by(key, false);
        t.layout(wide, 160, 1, s).unwrap();
        let flow = t.flow(TEXT, t.nodes[&TEXT].rect.w);
        let new = now(t);
        let [from, to] = [old, new].map(|its| its.line(&flow));
        let end = if up {
            new.range().start == 0
        } else {
            new.range().start == t.nodes[&TEXT].text.as_ref().unwrap().len()
        };
        let moves = if up { to < from } else { to > from };
        // Where it is can be seen, and in the end the last line.
        let seen = t.lines_in_view(TEXT, &flow);
        let shown = if moves || up { to } else { flow.len() - 1 };
        if !seen.contains(&shown) {
            return Err(format!("{key:?}: line {shown} of {seen:?}"));
        }
        if !moves {
            return if end {
                Ok(())
            } else {
                Err(format!("{key:?}: from {from} {old:?} to {to} {new:?}"))
            };
        }
    }
    Err(format!("{key:?} never comes to the end"))
}
/// From each place of the text, and from both ends of a line.
fn keys_move(t: &mut Tree, wide: u32, s: &Snapshot) -> Result<(), String> {
    t.focus(TEXT).unwrap();
    let text = t.nodes[&TEXT].text.clone().unwrap();
    let letters = text.grapheme_indices(true).map(|its| its.0);
    for at in letters.chain([text.len()]) {
        for at_end in [false, true] {
            for key in [Toward::Up, Toward::Down, Toward::PageUp, Toward::PageDown] {
                let caret = Selected::at(at, at_end);
                t.nodes.get_mut(&TEXT).unwrap().selected = Some(caret);
                t.layout(wide, 160, 1, s).unwrap();
                presses(t, key, wide, s).map_err(|e| format!("{at} {at_end}: {e}"))?
            }
        }
    }
    Ok(())
}
#[test]
fn each_key_moves_over_lines_of_numbers() {
    let many = |n: usize| "{1:}".repeat(n);
    for s in [english(), arabic()] {
        let mut t = window("Papera \nword word \n", true);
        let spans: Spans = (1..=25).map(|n| (7..11, Style::Mark(n))).collect();
        t.nodes.get_mut(&TEXT).unwrap().spans = Some(spans.into());
        show(&mut t, 160, 1, &s);
        keys_move(&mut t, 160, &s).unwrap();
        for text in [
            format!(
                "Paid{}\n\n{}now\n{}\nend{}",
                many(25),
                many(20),
                many(9),
                many(9)
            ),
            format!("{}\n{}", many(30), many(30)),
            format!("Paid{}", many(30)),
            format!("one word\n{}", many(30)),
            "one word and\n\nmore words\n".into(),
        ] {
            for wide in [40, 90, 160] {
                let mut t = window(&text, true);
                show(&mut t, wide, 1, &s);
                keys_move(&mut t, wide, &s).unwrap_or_else(|e| panic!("{wide} {text:?}: {e}"))
            }
        }
    }
}
/// Numbers at the end of a line belong to it: the keys show them with it, and one press leaves them all.
#[test]
fn numbers_behind_a_line_are_part_of_it_for_the_keys() {
    let s = english();
    let text = format!("one\n{}Paid{}", "a line\n".repeat(20), "{1:}".repeat(12));
    let mut t = window(&text, true);
    show(&mut t, 90, 1, &s);
    t.focus(TEXT).unwrap();
    let line = |t: &Tree| {
        let flow = t.flow(TEXT, t.nodes[&TEXT].rect.w);
        t.nodes[&TEXT].selected.unwrap().line(&flow)
    };
    t.select_by(Toward::Down, false);
    while line(&t) < 21 {
        t.select_by(Toward::Down, false);
        t.layout(90, 160, 1, &s).unwrap()
    }
    let flow = t.flow(TEXT, t.nodes[&TEXT].rect.w);
    let seen = t.lines_in_view(TEXT, &flow);
    assert!(flow.len() > 23, "{}", flow.len());
    assert!(seen.contains(&21) && seen.end == flow.len(), "{seen:?}");
    // Behind the last letter, however the caret came there.
    let len = t.nodes[&TEXT].text.as_ref().unwrap().len();
    for at_end in [false, true] {
        t.nodes.get_mut(&TEXT).unwrap().selected = Some(Selected::at(len, at_end));
        t.select_by(Toward::Up, false);
        assert_eq!(line(&t), 20, "{at_end}")
    }
}
/// The button is held above or below the view, until the first or the last line is there.
fn drags(t: &mut Tree, wide: u32, s: &Snapshot) -> Result<(), String> {
    let (len, r) = (
        t.nodes[&TEXT].text.as_ref().unwrap().len(),
        t.nodes[&TEXT].rect,
    );
    let lines = t.flow(TEXT, r.w).len();
    for (y, end) in [(200, len), (-40, 0)] {
        let Some(on) = t.text_at(TEXT, r.x + 5, 80.min(r.y + r.h as i32 - 1)) else {
            return Ok(());
        };
        t.press_text(TEXT, &on, false, false);
        let caret = |t: &Tree| t.nodes[&TEXT].selected.unwrap();
        let mut tries = 0;
        while caret(t).caret() != end {
            t.drag_text(r.x + 5, y);
            show(t, wide, 1, s);
            tries += 1;
            if tries > lines + 2 {
                return Err(format!("the pointer at {y} stays at {:?}", caret(t)));
            }
        }
        t.unpress()
    }
    Ok(())
}
/// Texts that grow in any pieces, with marks at any place, keys and the pointer, in narrow places.
#[test]
fn a_walk_over_marks_never_stops() {
    let pieces = [
        "e",
        "\u{301}",
        "\u{200d}",
        "👩",
        "🇫",
        "\u{1}",
        "\u{202e}",
        "\t",
        "\r",
        "\n",
        "\r\n",
        "ש",
        "日",
        " ",
        "word ",
        "long-word",
        "- ",
        "1. ",
    ];
    let mut dice = 5u64;
    let mut below = |n: usize| {
        dice ^= dice << 13;
        dice ^= dice >> 7;
        dice ^= dice << 17;
        (dice % n as u64) as usize
    };
    let snapshots = [english(), arabic()];
    let mut steps = 0;
    for round in 0..40 {
        let (s, wide) = (&snapshots[round % 2], 30 + below(170) as u32);
        let (mut text, mut spans) = (String::new(), Spans::new());
        let mut old = None;
        for _ in 0..8 {
            for _ in 0..below(6) {
                text += pieces[below(pieces.len())]
            }
            let places = (0..=text.len()).filter(|at| text.is_char_boundary(*at));
            let places: Vec<_> = places.collect();
            for _ in 0..below(4) {
                // Also in what is there already, and up to a letter that comes later.
                let (one, other) = (places[below(places.len())], places[below(places.len())]);
                let range = [one..one, one.min(other)..one.max(other)][below(2)].clone();
                let style = match below(12) {
                    0 => Style::Item,
                    1 => Style::Code,
                    2 => Style::Block,
                    _ => Style::Mark(below(3) as u16),
                };
                let many = if style == Style::Item {
                    1
                } else {
                    [1, 1, 25][below(3)]
                };
                spans.extend(vec![(range, style); many])
            }
            spans.sort_by_key(|(range, _)| (range.start, std::cmp::Reverse(range.end)));
            let what = format!("{round} {wide} {text:?} {spans:?}");
            let mut t =
                grown(old, &text, &spans, wide, s).unwrap_or_else(|e| panic!("{what}: {e}"));
            // Without a letter nothing can be selected.
            let keys = if text.is_empty() { 0 } else { 12 };
            for _ in 0..keys {
                t.focus(TEXT).unwrap();
                let key = match below(12) {
                    0 => Toward::Left,
                    1 => Toward::Right,
                    2 => Toward::Home,
                    3 => Toward::End,
                    4 | 5 => Toward::Up,
                    6 | 7 => Toward::Down,
                    8 | 9 => Toward::PageUp,
                    _ => Toward::PageDown,
                };
                t.select_by(key, false);
                t.layout(wide, 160, 1, s).unwrap();
                steps += 1;
                if below(6) == 0
                    && matches!(
                        key,
                        Toward::Up | Toward::Down | Toward::PageUp | Toward::PageDown
                    )
                {
                    presses(&mut t, key, wide, s).unwrap_or_else(|e| panic!("{what}: {e}"))
                }
            }
            if below(4) == 0 {
                show(&mut t, wide, 1, s);
                drags(&mut t, wide, s).unwrap_or_else(|e| panic!("{what}: {e}"))
            }
            old = Some(t)
        }
    }
    assert!(steps > 3_000)
}
#[test]
fn the_label_of_a_text_mark_shares_no_words_out_of_view() {
    let s = english();
    let long = format!("{{1:Paper\n{}OFFSCREEN}}", "a line\n".repeat(15));
    let mut t = window(&long, true);
    show(&mut t, 300, 1, &s);
    let told = Publisher::new(WINDOW).publish(&t).unwrap().clone();
    let text = told.nodes.iter().find(|n| n.role == Role::Text).unwrap();
    let button = told.nodes.iter().find(|n| n.role == Role::Button).unwrap();
    let words = text.value.as_ref().unwrap();
    assert!(words.contains("Paper") && !words.contains("OFFSCREEN"));
    assert!(!button.label.contains("OFFSCREEN"), "{}", button.label);
}
#[test]
fn an_old_text_mark_is_forgotten_when_the_words_are_plain() {
    let s = english();
    let mut names = Names::default();
    let mut t = window("{1:Order 1042}", true);
    show(&mut t, 300, 1, &s);
    let first = t
        .describe(
            &mut names,
            WINDOW,
            |_| About::default(),
            |_| Whole::default(),
        )
        .unwrap();
    let number = first
        .nodes
        .iter()
        .find(|n| n.role == Role::Button)
        .unwrap()
        .id;
    assert!(names.text_mark(number).is_some());
    let mut plain = window("Order 1042", true);
    show(&mut plain, 300, 1, &s);
    let next = plain
        .describe(
            &mut names,
            WINDOW,
            |_| About::default(),
            |_| Whole::default(),
        )
        .unwrap();
    assert!(next.nodes.iter().all(|n| n.role != Role::Button));
    assert!(names.text_mark(number).is_none());
}
#[test]
fn the_line_under_a_reference_is_two_points_and_spares_descenders() {
    let s = english();
    for scale in [1, 2] {
        let mut plain = window("gypsy", false);
        let mut t = window("{12:gypsy}", false);
        for tree in [&mut t, &mut plain] {
            show(tree, 300, scale, &s);
        }
        let flow = t.flow(TEXT, 300);
        let by = usize::from(scale);
        let first = by * flow.marks_in(0)[0].1.unwrap() as usize;
        let width = plain
            .line_now(TEXT, &plain.flow(TEXT, 300), 0)
            .unwrap()
            .across(5) as usize;
        let [new, old] = [&t, &plain].map(|t| super::paint(t, &s, scale, true));
        let mut under = 0;
        for y in 0..t.nodes[&TEXT].line_height as usize * by {
            let at = y * 301 * by;
            let source = &old[at..][..width];
            let drawn = &new[at + first..][..width];
            if source != drawn {
                assert!(
                    source.iter().all(|px| *px == source[0]),
                    "a letter lost pixels at {y}"
                );
                assert!(drawn.iter().all(|px| px & 0xffffff == seal(&s)));
                under += 1;
            }
        }
        assert_eq!(under, 2 * by);
    }
}

/// A button cannot say the part omitted at the paragraph's byte limit,
/// even on a large display with room for all the lines.
#[test]
fn the_button_respects_the_paragraph_limit() {
    let s = english();
    let long = format!(
        "{}{{9:OMITTED}}",
        "wide enough to fill this line\n".repeat(140)
    );
    let mut t = window(&long, true);
    t.layout(900, 4000, 1, &s).unwrap();
    let mut p = Publisher::new(WINDOW);
    let shown = p.publish(&t).unwrap();
    let text = shown.nodes.iter().find(|n| n.role == Role::Text).unwrap();
    assert!(text.more > 0);
    assert!(!text.value.as_ref().unwrap().contains("OMITTED"));
    let button = shown.nodes.iter().find(|n| n.role == Role::Button).unwrap();
    assert_eq!(button.label, "9");
    assert_eq!(button.value, None);
}

#[test]
fn making_the_paragraph_private_withdraws_its_mark() {
    let mut t = window("{1:Paper}", true);
    let s = english();
    show(&mut t, 300, 1, &s);
    let mut p = Publisher::new(WINDOW);
    let shown = p.publish(&t).unwrap();
    let button = shown.nodes.iter().find(|n| n.role == Role::Button).unwrap();
    let request = shown.request(button.id, PRESS).unwrap();
    t.nodes.get_mut(&2).unwrap().private = true;
    let caller = Peer {
        session: 1,
        uid: 0,
        app: 2,
        pid: 3,
    };
    assert_eq!(
        p.receive(&mut t, Synthetic { caller, request }),
        Err(semantics::Error::Stale)
    );
    let private = p.publish(&t).unwrap();
    assert!(
        private
            .nodes
            .iter()
            .all(|n| n.role != Role::Button && !n.label.contains("Paper"))
    );
}

/// The reading size already has room below its letters.
#[test]
fn a_number_uses_the_existing_space_in_reading_text() {
    let s = english();
    for scale in [1, 2] {
        let mut plain = window("gypsy", false);
        let mut marked = window("{12:gypsy}", true);
        for t in [&mut plain, &mut marked] {
            t.nodes.get_mut(&TEXT).unwrap().large = true;
            show(t, 300, scale, &s);
        }
        let high = plain.nodes[&TEXT].line_height;
        assert_eq!(marked.nodes[&TEXT].line_height, high);
        let flow = marked.flow(TEXT, 300);
        let by = usize::from(scale);
        let start = by * flow.marks_in(0)[0].1.unwrap() as usize;
        let wide = plain
            .line_now(TEXT, &plain.flow(TEXT, 300), 0)
            .unwrap()
            .across(5) as usize;
        let [before, after] = [&plain, &marked].map(|t| super::paint(t, &s, scale, true));
        for y in 0..high as usize * by {
            let from = y * 301 * by;
            let old = &before[from..][..wide];
            let new = &after[from + start..][..wide];
            if y < (high as usize - 2) * by {
                assert!(old == new, "letter changed at {y}");
            } else {
                assert!(old.iter().all(|px| *px == old[0]));
                assert!(new.iter().all(|px| px & 0xffffff == seal(&s)));
            }
        }
    }
}

/// With the keyboard focus a reference must be just as legible.
#[test]
fn the_focus_outline_preserves_the_letters_of_a_reference() {
    let s = english();
    for scale in [1, 2] {
        for large in [true, false] {
            for word in ["WW", "MMMM", "gypsy", "AA", "mi", "xx", "OO", "gg"] {
                let mut t = window(&format!("{{1:{word}}}"), true);
                t.nodes.get_mut(&TEXT).unwrap().large = large;
                show(&mut t, 300, scale, &s);
                let before = super::paint(&t, &s, scale, true);
                let flow = t.flow(TEXT, 300);
                let by = usize::from(scale);
                let start = by * flow.marks_in(0)[0].1.unwrap() as usize;
                let end = t.line_now(TEXT, &flow, 0).unwrap().across(word.len()) as usize;
                let h = t.nodes[&TEXT].line_height as usize;
                t.traverse(false);
                assert_eq!(t.focused_mark().unwrap().number, 1);
                let after = super::paint(&t, &s, scale, true);
                assert!(before != after);
                for y in 0..(h - 2) * by {
                    let at = y * 301 * by;
                    let blank = before[at + 290 * by];
                    for x in start..end {
                        if before[at + x] != blank {
                            assert_eq!(
                                before[at + x],
                                after[at + x],
                                "{word} ({x},{y}) scale {scale} large {large}"
                            );
                        }
                    }
                }
            }
        }
    }
}

/// Reintroducing a removed number must not give it the next Return.
#[test]
fn the_focus_does_not_return_to_a_reused_number() {
    let s = english();
    let mut t = window("{1:Paper} and {2:North}", true);
    show(&mut t, 300, 1, &s);
    t.traverse(false);
    assert_eq!(t.focused_mark().unwrap().number, 1);
    for text in ["Paper and {2:North}", "{1:Order} and {2:North}"] {
        let mut next = window(text, true);
        next.retain_controls(&t);
        next.adopt(&mut t);
        show(&mut next, 300, 1, &s);
        assert!(next.focused_mark().is_none(), "{text}");
        t = next;
    }
}

/// The paragraph can lose its layout entirely when its view has no width.
#[test]
fn the_revision_of_a_reference_does_not_depend_on_its_layout() {
    let s = english();
    let mut t = window("{1:Paper}", true);
    let mut p = Publisher::new(WINDOW);
    t.layout(300, 160, 1, &s).unwrap();
    let first = p.publish(&t).unwrap().revision;
    t.layout(0, 160, 1, &s).unwrap();
    let hidden = p.publish(&t).unwrap();
    assert!(hidden.nodes.iter().all(|n| n.role != Role::Button));
    assert_eq!(hidden.revision, first);
    t.layout(300, 160, 1, &s).unwrap();
    assert_eq!(p.publish(&t).unwrap().revision, first);
}

/// The box can fill the view before the first letter. Neither the
/// paragraph nor the name of its button can publish that letter.
#[test]
fn the_number_alone_does_not_make_its_words_visible() {
    let s = english();
    for scale in [1, 2] {
        for w in [18, 20, 21, 22, 44] {
            for cut in [false, true] {
                let mut t = window("{1:X}", true);
                t.layout(if cut { 100 } else { w }, 160, scale, &s).unwrap();
                if cut {
                    t.nodes.get_mut(&TEXT).unwrap().clip.w = w;
                }
                let n = &t.nodes[&TEXT];
                let flow = t.flow(TEXT, n.rect.w);
                let room = flow.rooms(0)[0].1 / u32::from(scale);
                assert_eq!(n.clip.w, w);
                assert_eq!(n.rect.w == w, !cut);
                let mut p = Publisher::new(WINDOW);
                let shown = p.publish(&t).unwrap();
                let text = shown.nodes.iter().find(|n| n.role == Role::Text).unwrap();
                let button = shown.nodes.iter().find(|n| n.role == Role::Button).unwrap();
                let words = text.value.as_deref().unwrap_or_default();
                assert_eq!(
                    words.contains('X'),
                    w > room,
                    "{w} {scale} cut {cut} {room} {words}"
                );
                assert_eq!(text.more, u64::from(w <= room));
                assert_eq!(
                    button.label,
                    if cut || w <= room { "1" } else { "X" },
                    "{w} {scale} cut {cut}"
                );
            }
        }
    }
}
