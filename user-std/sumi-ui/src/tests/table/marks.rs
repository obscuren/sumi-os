use super::*;
use crate::semantics::{About, Names, Whole};
use sumi_exchange::{
    semantics::{Role, Spot as Named, Surface},
    wire::Mark,
};

/// What a reader calls the things in the window: it knows them only from a description.
fn read(t: &Tree) -> (Names, sumi_exchange::semantics::Snapshot) {
    let mut names = Names::default();
    let surface = Surface {
        session: 1,
        generation: 2,
        window: 3,
    };
    let told = t.describe(
        &mut names,
        surface,
        |_| About::default(),
        |_| Whole::default(),
    );
    (names, told.unwrap())
}
fn at(number: u16, node: u64, key: Option<Id>) -> Mark {
    Mark {
        number,
        spot: Named { node, key },
    }
}
/// Mark these rows of the table or list with the element number 2.
fn mark_rows(t: &mut Tree, rows: &[(u16, Id)]) -> Vec<u16> {
    let (names, _) = read(t);
    let node = names.number(2).unwrap();
    let marks: Vec<_> = rows
        .iter()
        .map(|&(n, key)| at(n, node, Some(key)))
        .collect();
    t.point(&names, &marks)
}
fn seal(s: &Snapshot) -> u32 {
    sumi_gfx::Color::rgb(s.theme.seal).premultiplied() & 0xffffff
}
/// How many pixels of a place are red.
fn red(t: &Tree, s: &Snapshot, r: Rect) -> usize {
    let px = picture(t, s, 1);
    let wide = t.viewport.w as usize;
    let lines = (r.y..r.y + r.h as i32).map(|y| y as usize * wide);
    lines
        .flat_map(|from| &px[from + r.x as usize..][..r.w as usize])
        .filter(|px| **px & 0xffffff == seal(s))
        .count()
}
/// The keys of the rows on screen that have a mark, and nothing else is red.
fn marked(t: &Tree, s: &Snapshot) -> Vec<Id> {
    let n = &t.nodes[&2];
    let rows: Vec<_> = n.shown_rows().collect();
    let red: Vec<_> = rows
        .iter()
        .map(|(key, place)| (*key, red(t, s, *place)))
        .collect();
    let all: usize = red.iter().map(|row| row.1).sum();
    assert_eq!(all, self::red(t, s, t.viewport));
    red.into_iter()
        .filter(|row| row.1 > 0)
        .map(|row| row.0)
        .collect()
}

#[test]
fn a_mark_follows_its_row_through_a_sort() {
    let s = english();
    for rebuild in [true, false] {
        let orders = Orders::new(1..=6);
        let mut t = window(orders.clone(), Picked::default(), None);
        fit(&mut t, 8, 0, &s);
        assert_eq!(mark_rows(&mut t, &[(1, 2), (2, 5)]), [1, 2]);
        assert_eq!(marked(&t, &s), [2, 5]);
        if rebuild {
            t = rebuilt(&mut t, orders.turned(), Picked::default(), None)
        } else {
            t.table(2, columns(), orders.turned(), Picked::default(), None)
                .unwrap()
        }
        again(&mut t, &s);
        assert_eq!(marked(&t, &s), [5, 2]);
    }
}
#[test]
fn a_mark_stays_through_scrolling() {
    let s = english();
    let mut t = window(Orders::new(1..=50), Picked::default(), None);
    fit(&mut t, 5, 0, &s);
    assert_eq!(mark_rows(&mut t, &[(1, 2), (2, 40)]), [1, 2]);
    assert_eq!(marked(&t, &s), [2]);
    t.wheel(20, 60, 10);
    again(&mut t, &s);
    assert_eq!(marked(&t, &s), []);
    t.wheel(20, 60, 26);
    again(&mut t, &s);
    assert_eq!(marked(&t, &s), [40]);
    t.wheel(20, 60, -100);
    again(&mut t, &s);
    assert_eq!(marked(&t, &s), [2]);
}
#[test]
fn a_mark_goes_with_its_row() {
    let s = english();
    for rebuild in [true, false] {
        let mut t = window(Orders::new(1..=5), Picked::default(), None);
        fit(&mut t, 8, 0, &s);
        mark_rows(&mut t, &[(1, 2), (2, 4)]);
        // Another row has the place of the second one.
        change(&mut t, rebuild, [1, 9, 3, 4, 5], &s);
        assert_eq!(marked(&t, &s), [4]);
        // And one that comes back is as a new one.
        change(&mut t, rebuild, 1..=5, &s);
        assert_eq!(marked(&t, &s), [4]);
        // The same goes for the whole table.
        if rebuild {
            let mut without = Tree::new(1, Kind::Column).unwrap();
            without.viewport = t.viewport;
            without.retain_controls(&t);
            without.adopt(&mut t);
            again(&mut without, &s);
            t = rebuilt(&mut without, Orders::new(1..=5), Picked::default(), None);
            again(&mut t, &s);
            assert_eq!(marked(&t, &s), [])
        }
    }
}
#[test]
fn a_row_of_a_list_keeps_its_mark_too() {
    let s = english();
    let mut t = Tree::new(1, Kind::Column).unwrap();
    t.add(1, Node::new(2, Kind::List)).unwrap();
    let rows = |t: &mut Tree, keys: &[Id]| {
        let rows: Vec<_> = keys.iter().map(|key| (*key, "Order")).collect();
        t.items(2, &rows).unwrap();
        t.layout(301, 400, 1, &s).unwrap()
    };
    let red_rows = |t: &Tree| -> Vec<Id> {
        let rows = t.nodes[&2].rows_in_place();
        let red = rows.filter(|(.., place)| red(t, &s, *place) > 0);
        red.map(|(_, row, _)| row.0).collect()
    };
    rows(&mut t, &[1, 2, 3, 4]);
    assert_eq!(mark_rows(&mut t, &[(1, 2), (2, 7), (3, 4)]), [1, 3]);
    assert_eq!(red_rows(&t), [2, 4]);
    rows(&mut t, &[4, 3, 2, 1]);
    assert_eq!(red_rows(&t), [4, 2]);
    rows(&mut t, &[4, 3, 1]);
    rows(&mut t, &[1, 2, 3, 4]);
    assert_eq!(red_rows(&t), [4]);
    // One that is far down comes into view, and nothing is selected by that.
    let many: Vec<Id> = (1..=60).collect();
    rows(&mut t, &many);
    mark_rows(&mut t, &[(1, 50)]);
    assert_eq!(red_rows(&t), []);
    t.light(1, true);
    again(&mut t, &s);
    assert_eq!((red_rows(&t), t.chosen(2)), (vec![50], None));
}
#[test]
fn a_new_list_replaces_the_old() {
    let s = english();
    let mut t = window(Orders::new(1..=5), Picked::default(), None);
    fit(&mut t, 8, 0, &s);
    mark_rows(&mut t, &[(1, 2), (2, 4)]);
    t.light(2, false);
    picture(&t, &s, 1);
    t.take_damage();
    // The same ones again are no reason for a picture.
    let lit = red(&t, &s, t.viewport);
    assert_eq!(mark_rows(&mut t, &[(1, 3), (2, 4)]), [1, 2]);
    assert!(t.take_damage().is_some());
    assert_eq!(marked(&t, &s), [3, 4]);
    // The old one that stood out does not go on in the new list.
    assert!(red(&t, &s, t.viewport) < lit);
    assert_eq!(mark_rows(&mut t, &[(1, 3), (2, 4)]), [1, 2]);
    assert!(t.take_damage().is_none());
    assert_eq!(mark_rows(&mut t, &[]), []);
    assert!(t.take_damage().is_some());
    assert_eq!(marked(&t, &s), []);
}
#[test]
fn each_number_uses_sumi_white_and_bold_twelve_in_a_seventeen_point_box() {
    use sumi_gfx::{
        Canvas, Color, Format,
        text::{self, Face, Text},
    };
    let s = english();
    for scale in [1, 2] {
        let mut t = tree();
        t.layout(301, 160, scale, &s).unwrap();
        let (names, _) = read(&t);
        t.point(&names, &[at(12, names.number(4).unwrap(), None)]);
        let b = t.number_places(&s, scale)[0];
        let by = u32::from(scale);
        let line = text::layout("12", Face::Title, 12, scale).unwrap();
        let (w, h) = (line.width().div_ceil(by), line.height().div_ceil(by));
        assert_eq!((b.w, b.h), ((w + 4).max(17), 17));
        let actual = part(
            &t,
            &picture(&t, &s, scale),
            scale,
            Rect::new(b.x * by as i32, b.y * by as i32, b.w * by, b.h * by),
        );
        let mut reference = vec![0; actual.len()];
        let mut canvas = Canvas::new(
            &mut reference,
            b.w * by,
            b.h * by,
            (b.w * by) as usize,
            scale,
            Format::Opaque,
        )
        .unwrap();
        canvas.clear(Color::rgb(s.theme.seal));
        let origin = ((b.w - w) as i32 / 2, (b.h - h) as i32 / 2);
        Text::default()
            .draw(
                &mut canvas,
                origin,
                &line,
                Color::rgba(0xec, 0xeb, 0xe6, 255),
            )
            .unwrap();
        assert!(actual == reference, "different number at scale {scale}");
    }
}
#[test]
fn a_mark_has_number_and_frame() {
    let s = english();
    let mut t = tree();
    let (names, _) = read(&t);
    let button = names.number(4).unwrap();
    let plain = picture(&t, &s, 1);
    let places = |t: &Tree| -> Vec<Rect> { t.nodes.values().map(|n| n.rect).collect() };
    let before = places(&t);
    assert_eq!(t.point(&names, &[at(12, button, None)]), [12]);
    let place = t.nodes[&4].rect;
    let (px, wide) = (picture(&t, &s, 1), t.viewport.w as i32);
    let pixel = |x: i32, y: i32| px[(y * wide + x) as usize] & 0xffffff;
    let (right, low) = (place.x + place.w as i32 - 1, place.y + place.h as i32 - 1);
    // Two pixels on each side.
    for by in 0..2 {
        for x in place.x..=right {
            assert_eq!([pixel(x, place.y + by), pixel(x, low - by)], [seal(&s); 2])
        }
        for y in place.y..=low {
            assert_eq!(
                [pixel(place.x + by, y), pixel(right - by, y)],
                [seal(&s); 2]
            )
        }
    }
    // The number is a word of its own.
    assert_eq!(t.drawn().iter().filter(|text| *text == "12").count(), 1);
    let letters = 0xecebe6;
    let [number] = t.number_places(&s, 1)[..] else {
        panic!()
    };
    let in_box = (number.x..number.x + number.w as i32)
        .flat_map(|x| (number.y..number.y + number.h as i32).map(move |y| (x, y)))
        .filter(|(x, y)| pixel(*x, *y) == letters);
    assert!(in_box.count() > 5);
    // Beside it all is as it was, and nothing moved.
    for (i, (a, b)) in plain.iter().zip(&px).enumerate() {
        let (x, y) = (i as i32 % wide, i as i32 / wide);
        assert!(
            a == b || contains(place, x, y) || contains(number, x, y),
            "{x} {y}"
        )
    }
    assert_eq!(places(&t), before);
    // One that stands out has more red, and only that one.
    let quiet = red(&t, &s, place);
    t.light(12, false);
    assert!(red(&t, &s, place) > quiet);
    t.light(3, false);
    assert_eq!(red(&t, &s, place), quiet);
    t.light(12, false);
    t.light(0, false);
    assert_eq!(red(&t, &s, place), quiet);
}
#[test]
fn what_a_mark_must_not_cover_stays_in_sight() {
    let s = english();
    let mut t = Tree::new(1, Kind::Column).unwrap();
    t.add(1, Node::new(2, Kind::Checkbox).label("Paid").checked(true))
        .unwrap();
    t.add(1, Node::new(3, Kind::Button).label("Send the order"))
        .unwrap();
    t.layout(301, 160, 1, &s).unwrap();
    let (names, _) = read(&t);
    let number = |id| names.number(id).unwrap();
    // Whether the box is ticked.
    let r = t.nodes[&2].rect;
    let tick = Rect::new(r.x + 2, r.y + r.h as i32 / 2 - 7, 14, 14);
    let ink = sumi_gfx::Color::rgb(s.theme.ink).premultiplied() & 0xffffff;
    let dark = |t: &Tree| {
        let px = picture(t, &s, 1);
        let all = (tick.y..tick.y + 14).flat_map(|y| (tick.x..tick.x + 14).map(move |x| (x, y)));
        all.filter(|(x, y)| px[(y * 301 + x) as usize] & 0xffffff == ink)
            .count()
    };
    let before = dark(&t);
    assert!(before > 5);
    let marks = [
        at(1, number(2), None),
        at(7, number(3), None),
        at(8, number(3), None),
    ];
    assert_eq!(t.point(&names, &marks), [1, 7, 8]);
    assert_eq!(dark(&t), before);
    // Of two marks at one thing both numbers can be read.
    let r = t.nodes[&3].rect;
    let places = t.number_places(&s, 1);
    assert_eq!((places.len(), places[1].w), (2, 2 * 17));
    assert!(red(&t, &s, r) > 0);
    // The keys are still seen to go to it.
    t.focus(3).unwrap();
    let outline = sumi_gfx::Color::rgb(s.theme.outline).premultiplied() & 0xffffff;
    let px = picture(&t, &s, 1);
    assert_eq!(px[(r.y * 301 + r.x + 50) as usize] & 0xffffff, outline);
}
#[test]
fn a_mark_is_cut_off_where_its_row_is() {
    let s = english();
    let mut t = window(Orders::new(1..=30), Picked::default(), None);
    // Half of the sixth row can be seen.
    fit(&mut t, 5, 12, &s);
    mark_rows(&mut t, &[(1, 6)]);
    assert_eq!(marked(&t, &s), [6]);
    let line = t.nodes[&2].line_height as i32;
    assert_eq!(
        t.nodes[&2].shown_rows().last().unwrap().1,
        Rect::new(0, 6 * line, 301 - t.nodes[&2].bar.w, 12)
    );
    // Scrolled under the header, the names of the columns stay as they are.
    t.wheel(20, 60, 5);
    again(&mut t, &s);
    let n = t.nodes.get_mut(&2).unwrap();
    n.scroll += 7;
    t.invalidate(2);
    again(&mut t, &s);
    assert_eq!(t.nodes[&2].shown_rows().next().unwrap().0, 6);
    assert_eq!(marked(&t, &s), [6]);
}
#[test]
fn light_scrolls_only_if_told() {
    let s = english();
    let chosen = picked(&[2], 2, 2);
    let mut t = window(Orders::new(1..=50), chosen.clone(), None);
    t.add(1, Node::new(3, Kind::Button).label("Save")).unwrap();
    fit(&mut t, 6, 0, &s);
    t.focus(3).unwrap();
    mark_rows(&mut t, &[(1, 40)]);
    let first = |t: &Tree| t.nodes[&2].shown_rows().next().unwrap().0;
    t.light(1, false);
    again(&mut t, &s);
    assert_eq!(first(&t), 1);
    // Unknown numbers and none bring nothing.
    for number in [0, 2] {
        t.light(number, true);
        again(&mut t, &s);
        assert_eq!(first(&t), 1);
    }
    t.light(1, true);
    again(&mut t, &s);
    assert_eq!(marked(&t, &s), [40]);
    // What a person had selected and where the keys go stay.
    assert_eq!((t.picked(2), t.focused()), (Some(chosen), Some(3)));
    // One that is in view stays where it is.
    let there = first(&t);
    t.light(1, true);
    again(&mut t, &s);
    assert_eq!(first(&t), there);
}
#[test]
fn light_moves_the_areas_around_it() {
    let s = english();
    let mut t = Tree::new(1, Kind::Column).unwrap();
    t.add(1, Node::new(9, Kind::Scroll).grow(1)).unwrap();
    t.add(9, Node::new(8, Kind::Column)).unwrap();
    for id in 10..40 {
        // One that is off can be shown too.
        t.add(8, Node::new(id, Kind::Button).label("Open")).unwrap();
        t.enable(id, false).unwrap()
    }
    t.add(8, Node::new(2, Kind::Table).min(100, 120)).unwrap();
    t.table(2, columns(), Orders::new(1..=30), Picked::default(), None)
        .unwrap();
    t.layout(301, 200, 1, &s).unwrap();
    let (names, _) = read(&t);
    let marks = [
        at(1, names.number(30).unwrap(), None),
        at(2, names.number(2).unwrap(), Some(25)),
    ];
    assert_eq!(t.point(&names, &marks), [1, 2]);
    assert_eq!(red(&t, &s, t.viewport), 0);
    t.light(1, true);
    again(&mut t, &s);
    let n = &t.nodes[&30];
    assert_eq!(n.clip, n.rect);
    assert!(red(&t, &s, n.rect) > 0);
    t.light(2, true);
    again(&mut t, &s);
    let n = &t.nodes[&2];
    let row = n.shown_rows().find(|row| row.0 == 25).unwrap().1;
    assert_eq!(layout::clip(n.clip, row), row);
    assert_eq!(row.h, n.line_height);
    assert!(red(&t, &s, row) > 0);
}
#[test]
fn a_mark_on_a_private_part_is_refused() {
    let s = english();
    let build = |private: bool| {
        let mut t = Tree::new(1, Kind::Column).unwrap();
        t.add(1, Node::new(5, Kind::Column).private(private).grow(1))
            .unwrap();
        t.add(5, Node::new(2, Kind::Table).grow(1)).unwrap();
        let mut columns = columns();
        columns[1].private = true;
        t.table(2, columns, Orders::new(1..=5), Picked::default(), None)
            .unwrap();
        t.add(5, Node::new(3, Kind::Button).label("Pay")).unwrap();
        t.add(1, Node::new(4, Kind::Secret).label("Password"))
            .unwrap();
        t
    };
    let mut t = build(false);
    t.layout(301, 200, 1, &s).unwrap();
    let (names, told) = read(&t);
    let number = |id| names.number(id).unwrap();
    let header = told.nodes.iter().find(|n| n.role == Role::Header).unwrap();
    let marks = [
        at(1, number(2), Some(1)),
        at(2, number(3), None),
        // A password, a place that only holds others, and the name of a column.
        at(3, number(4), None),
        at(4, number(1), None),
        at(5, header.id, None),
        // A row that is not there, a row of a button, and a number that nothing has.
        at(6, number(2), Some(77)),
        at(7, number(3), Some(1)),
        at(8, 9_999, None),
        // Only the first of two with the same number.
        at(2, number(2), Some(3)),
    ];
    assert_eq!(t.point(&names, &marks), [1, 2]);
    // The numbers are still known when it has become private.
    let mut hidden = build(true);
    hidden.viewport = t.viewport;
    hidden.retain_controls(&t);
    hidden.adopt(&mut t);
    again(&mut hidden, &s);
    assert_eq!(red(&hidden, &s, hidden.viewport), 0);
    assert_eq!(hidden.point(&names, &marks), []);
    assert_eq!(red(&hidden, &s, hidden.viewport), 0);
}
/// A picture asks only for the rows in it, and a change of the rows only for what they show, if the marked
/// ones have kept their places.
#[test]
fn marks_do_not_walk_a_long_table() {
    let s = english();
    let rows = Orders::new(1..=50_000);
    let mut t = window(rows.clone(), Picked::default(), None);
    fit(&mut t, 6, 0, &s);
    let all: Vec<_> = (0..64).map(|n| (n + 1, u64::from(n) * 700 + 1)).collect();
    assert_eq!(mark_rows(&mut t, &all).len(), 64);
    rows.keys.set(0);
    rows.asked.set(0);
    for _ in 0..10 {
        t.wheel(20, 60, 3);
        again(&mut t, &s);
        picture(&t, &s, 1);
    }
    assert!(rows.keys.get() <= 100 && rows.asked.get() <= 100);
    // A copy of the same rows keeps their version.
    let same = Orders::with(rows.rows.clone(), rows.version);
    t = rebuilt(&mut t, same.clone(), Picked::default(), None);
    again(&mut t, &s);
    picture(&t, &s, 1);
    assert!(same.keys.get() <= 100, "{}", same.keys.get());
    // For new content with 64 marks, one pass over the keys suffices.
    let changed = Orders::new(1..=50_000);
    t = rebuilt(&mut t, changed.clone(), Picked::default(), None);
    again(&mut t, &s);
    picture(&t, &s, 1);
    assert!((50_000..=50_100).contains(&changed.keys.get()));
    assert!(changed.asked.get() <= 12);
}
/// The place of a row in pixels of the screen, without the border of the table or list around it.
fn on_the_screen(place: Rect, scale: u8) -> Rect {
    let by = u32::from(scale);
    let (x, y) = (place.x * by as i32, place.y * by as i32);
    Rect::new(x + by as i32, y, (place.w - 2) * by, place.h * by)
}
fn part(t: &Tree, px: &[u32], scale: u8, r: Rect) -> Vec<u32> {
    let wide = t.viewport.w as usize * usize::from(scale);
    let lines = (r.y as usize..).take(r.h as usize);
    let part = lines.flat_map(|y| &px[y * wide + r.x as usize..][..r.w as usize]);
    part.copied().collect()
}
/// Check that the number of a row covers nothing. `blank` is the same window without texts. So the box
/// has to look the same in both, and what differs is beside it. Returns where that starts.
fn text_beside_number(t: &Tree, blank: &Tree, s: &Snapshot, place: Rect, scale: u8) -> u32 {
    let (px, empty) = (picture(t, s, scale), picture(blank, s, scale));
    let row = on_the_screen(place, scale);
    let by = u32::from(scale);
    // A line of pixels above the digits, where the box is only red.
    let top = Rect::new(
        row.x,
        row.y + (place.h as i32 / 2 - 7) * by as i32,
        row.w,
        1,
    );
    let mut line = part(t, &empty, scale, top);
    if s.locale.rtl() {
        line.reverse()
    }
    let taken = line.iter().take_while(|px| **px & 0xffffff == seal(s));
    let taken = taken.count() as u32;
    assert!(taken >= 16 * by, "{taken}");
    let differs = |x: &u32| {
        // Counted from where a line starts.
        let x = s.locale.leading(row.w, 1, *x);
        let column = Rect::new(row.x + x as i32, row.y, 1, row.h);
        part(t, &px, scale, column) != part(t, &empty, scale, column)
    };
    let first = (0..row.w).find(differs).unwrap();
    assert!(first > taken, "{first} {taken}");
    first
}
#[test]
fn a_number_covers_no_letter_of_its_row() {
    let s = english();
    for scale in [1, 2] {
        for (first, end) in [
            (100, false),
            (100, true),
            (24, false),
            (12, false),
            (4, true),
        ] {
            for number in [3, 12, 60_000] {
                let build = |names: Id| {
                    let mut t = window(Orders::new(1..=4), Picked::default(), None);
                    let mut columns = columns();
                    (columns[0].width, columns[0].grow, columns[0].end) = (first, 0, end);
                    (columns[1].grow, columns[1].end) = (1, false);
                    // The rows have no cells for other columns.
                    columns.iter_mut().for_each(|column| column.key += names);
                    t.table(2, columns, Orders::new(1..=4), Picked::default(), None)
                        .unwrap();
                    t.layout(301, 160, scale, &s).unwrap();
                    t
                };
                let (mut t, mut blank) = (build(0), build(70));
                let places: Vec<_> = t.nodes[&2].shown_rows().collect();
                let place = places[1].1;
                let before = picture(&t, &s, scale);
                mark_rows(&mut t, &[(number, 2)]);
                mark_rows(&mut blank, &[(number, 2)]);
                let after = picture(&t, &s, scale);
                // The other rows are the same in every byte.
                for (key, place) in &places {
                    let row = on_the_screen(*place, scale);
                    let same = part(&t, &before, scale, row) == part(&t, &after, scale, row);
                    assert_eq!(same, *key != 2, "{key}")
                }
                let text = text_beside_number(&t, &blank, &s, place, scale);
                // One that stands out moves nothing.
                t.light(number, false);
                blank.light(number, false);
                assert_eq!(text_beside_number(&t, &blank, &s, place, scale), text);
                // A text at the end of a wide column stays where it was.
                if end && first == 100 && number < 100 {
                    let row = on_the_screen(place, scale);
                    let by = i32::from(scale);
                    let (x, w) = (row.x + text as i32, (99 - 1) * by - text as i32);
                    let text = Rect::new(x, row.y + 5 * by, w as u32, row.h - 10 * by as u32);
                    assert_eq!(
                        part(&t, &before, scale, text),
                        part(&t, &after, scale, text)
                    );
                }
            }
        }
    }
}
#[test]
fn a_text_beside_a_number_is_cut_off_as_in_a_narrower_cell() {
    let s = english();
    let mut t = window(Orders::new(1..=4), Picked::default(), None);
    let mut narrow = columns();
    (narrow[0].width, narrow[0].grow) = (60, 0);
    t.table(2, narrow, Orders::new(1..=4), Picked::default(), None)
        .unwrap();
    t.layout(301, 160, 1, &s).unwrap();
    let drawn = |t: &Tree| {
        picture(t, &s, 1);
        t.drawn()
    };
    let before = drawn(&t);
    assert!(before.iter().all(|text| !text.ends_with('…')));
    mark_rows(&mut t, &[(1, 2)]);
    let mut after = drawn(&t);
    let cut = after.iter().position(|text| text.ends_with('…')).unwrap();
    assert!("Order 2".starts_with(after[cut].trim_end_matches('…')));
    after[cut] = "Order 2".into();
    // Only the number is new.
    after.retain(|text| text != "1");
    assert_eq!(after, before);
}
#[test]
fn a_number_covers_no_letter_of_a_list() {
    let s = english();
    for (quiet, scale) in [(false, 1), (false, 2), (true, 1), (true, 2)] {
        let mut t = Tree::new(1, Kind::Column).unwrap();
        let mut list = Node::new(2, Kind::List).grow(1);
        list.quiet = quiet;
        t.add(1, list).unwrap();
        let long = "Order of a customer with a very long name that has no room here at all";
        t.items(2, &[(1, "Order 1"), (2, "Order 2"), (3, long)])
            .unwrap();
        t.layout(301, 160, scale, &s).unwrap();
        let row = |t: &Tree, at: usize| t.nodes[&2].rows_in_place().nth(at).unwrap().2;
        let told = |t: &Tree| read(t).1.nodes;
        let before = told(&t);
        assert_eq!(mark_rows(&mut t, &[(12, 2), (4, 3)]), [12, 4]);
        let mut blank = Tree::new(1, Kind::Column).unwrap();
        let mut list = Node::new(2, Kind::List).grow(1);
        list.quiet = quiet;
        blank.add(1, list).unwrap();
        blank.items(2, &[(1, ""), (2, ""), (3, "")]).unwrap();
        blank.layout(301, 160, scale, &s).unwrap();
        mark_rows(&mut blank, &[(12, 2), (4, 3)]);
        for at in [1, 2] {
            text_beside_number(&t, &blank, &s, row(&t, at), scale);
        }
        assert!(t.drawn().iter().any(|text| text.ends_with('…')));
        // Nothing but the picture is another.
        assert!(told(&t) == before);
    }
}
#[test]
fn a_mark_changes_no_place_that_can_be_hit() {
    let s = english();
    let mut t = window(Orders::new(1..=9), picked(&[3], 3, 3), None);
    t.add(1, Node::new(3, Kind::Row)).unwrap();
    t.add(3, Node::new(4, Kind::Button).label("Pay")).unwrap();
    t.add(3, Node::new(5, Kind::Button).label("Send")).unwrap();
    t.layout(301, 200, 1, &s).unwrap();
    let all = |t: &Tree| {
        let points = (0..200).flat_map(|y| (0..301).map(move |x| (x, y)));
        let hits: Vec<_> = points
            .map(|(x, y)| (t.hit(x, y), t.table_at(2, x, y)))
            .collect();
        (hits, t.picked(2), read(t).1.nodes)
    };
    let before = all(&t);
    mark_rows(&mut t, &[(1, 2), (2, 3)]);
    assert!(all(&t) == before);
    let (names, _) = read(&t);
    let marks = [
        at(1, names.number(2).unwrap(), Some(3)),
        at(2, names.number(4).unwrap(), None),
        at(12, names.number(5).unwrap(), None),
    ];
    assert_eq!(t.point(&names, &marks), [1, 2, 12]);
    picture(&t, &s, 1);
    assert!(all(&t) == before);
}
/// Where the boxes with a number are that stand beside their elements: the red that is in none of them.
fn outside(t: &Tree, s: &Snapshot, scale: u8) -> Option<Rect> {
    let (px, by) = (picture(t, s, scale), i32::from(scale));
    let wide = t.viewport.w as i32 * by;
    let things = |x: i32, y: i32| {
        let mut all = t.nodes.values().filter(|n| !n.kind.container());
        all.any(|n| contains(n.clip, x / by, y / by))
    };
    let red = px.iter().enumerate().filter_map(|(i, px)| {
        let (x, y) = (i as i32 % wide, i as i32 / wide);
        (px & 0xffffff == seal(s) && !things(x, y)).then_some((x / by, y / by))
    });
    red.fold(None, |all: Option<Rect>, (x, y)| {
        let all = all.unwrap_or(Rect::new(x, y, 1, 1));
        let (left, top) = (all.x.min(x), all.y.min(y));
        let right = (all.x + all.w as i32).max(x + 1);
        let end = (all.y + all.h as i32).max(y + 1);
        Some(Rect::new(
            left,
            top,
            (right - left) as u32,
            (end - top) as u32,
        ))
    })
}
/// A button with so much room at its left and its right, and with a text above it or not.
fn beside(left: u32, right: u32, above: bool, kind: Kind) -> Tree {
    let mut t = Tree::new(1, Kind::Column).unwrap();
    let top = if above { Kind::Label } else { Kind::Column };
    let mut top = Node::new(9, top).min(301, 40);
    if above {
        top = top.label("Orders")
    }
    t.add(1, top).unwrap();
    t.add(1, Node::new(8, Kind::Row)).unwrap();
    for (id, wide) in [(5, left), (4, 0), (6, right)] {
        let node = match id {
            4 => Node::new(4, kind).label("Send"),
            _ if wide > 0 => Node::new(id, Kind::Column).min(wide, 10),
            _ => Node::new(id, Kind::Button).label("Open"),
        };
        t.add(8, node).unwrap()
    }
    t
}
#[test]
fn the_number_of_a_button_stands_beside_it() {
    let s = english();
    for scale in [1, 2] {
        for number in [2, 12] {
            let place = |left, right, above| {
                let mut t = beside(left, right, above, Kind::Button);
                t.layout(301, 160, scale, &s).unwrap();
                let plain = picture(&t, &s, scale);
                let (names, _) = read(&t);
                t.point(&names, &[at(number, names.number(4).unwrap(), None)]);
                let r = t.nodes[&4].rect;
                let at = outside(&t, &s, scale);
                // Standing out changes no place, and without the mark all is as it was.
                t.light(number, false);
                assert_eq!(outside(&t, &s, scale), at);
                t.point(&names, &[]);
                assert!(picture(&t, &s, scale) == plain);
                (r, at)
            };
            let end = |r: Rect| r.x + r.w as i32;
            let (r, at) = place(60, 60, false);
            assert_eq!(at.map(end), Some(r.x));
            let (r, at) = place(0, 60, false);
            assert_eq!(at.unwrap().x, end(r));
            let (r, at) = place(0, 0, false);
            let at = at.unwrap();
            assert_eq!((at.x, at.y + at.h as i32), (r.x, r.y));
            // Its neighbours and the heading leave room only below.
            let (r, at) = place(0, 0, true);
            let at = at.unwrap();
            assert_eq!((at.x, at.y), (r.x, r.y + r.h as i32));
        }
    }
}
#[test]
fn the_number_of_a_choice_stays_at_its_end() {
    let s = english();
    // As wide as its words, so the number is behind them.
    let mut t = beside(60, 60, false, Kind::Checkbox);
    t.layout(301, 160, 1, &s).unwrap();
    let (names, _) = read(&t);
    t.point(&names, &[at(2, names.number(4).unwrap(), None)]);
    let r = t.nodes[&4].rect;
    // The frame surrounds the tick. The number starts just beyond it.
    let number = t.number_places(&s, 1)[0];
    assert_eq!(number.x, r.x + r.w as i32);
    assert!(red(&t, &s, number) > 0);
    assert!(t.drawn().iter().any(|text| text == "2"));
}
#[test]
fn numbers_side_by_side_do_not_meet() {
    let s = english();
    let mut t = Tree::new(1, Kind::Column).unwrap();
    t.add(1, Node::new(9, Kind::Column).min(301, 40)).unwrap();
    t.add(1, Node::new(8, Kind::Row)).unwrap();
    for id in 2..6 {
        t.add(8, Node::new(id, Kind::Button).label("I")).unwrap()
    }
    t.layout(301, 160, 1, &s).unwrap();
    let (names, _) = read(&t);
    let marks: Vec<_> = (2..6)
        .map(|id| at(60_000 + id as u16, names.number(id).unwrap(), None))
        .collect();
    assert_eq!(t.point(&names, &marks).len(), 4);
    let places = t.number_places(&s, 1);
    assert_eq!(places.len(), 4);
    assert!(places[0].y < t.nodes[&2].rect.y);
    for (i, a) in places.iter().enumerate() {
        for b in &places[..i] {
            assert_eq!(layout::clip(*a, *b), EMPTY)
        }
    }
}
#[test]
fn a_number_stays_in_the_area_of_its_element() {
    let s = english();
    let mut t = Tree::new(1, Kind::Row).unwrap();
    t.add(1, Node::new(9, Kind::Column).min(60, 10)).unwrap();
    t.add(1, Node::new(8, Kind::Scroll).grow(1)).unwrap();
    t.add(8, Node::new(7, Kind::Column)).unwrap();
    for id in 20..40 {
        t.add(7, Node::new(id, Kind::Button).label("Open")).unwrap()
    }
    t.layout(301, 160, 1, &s).unwrap();
    let (names, _) = read(&t);
    t.point(&names, &[at(2, names.number(20).unwrap(), None)]);
    // The empty place at the left belongs to another area.
    let area = t.nodes[&8].clip;
    let all = red(&t, &s, t.viewport);
    assert!(all > 0);
    assert_eq!(red(&t, &s, area), all);
    let [place] = t.number_places(&s, 1)[..] else {
        panic!()
    };
    assert_eq!(layout::clip(area, place), place);
    // Scrolled away there is nothing of it.
    t.wheel(200, 60, 100);
    again(&mut t, &s);
    assert_eq!(red(&t, &s, t.viewport), 0);
}
/// None of these has room beside it, at the edge of the window or of a bar, so the number is whole and inside.
#[test]
fn a_number_is_never_cut_off_by_the_edge() {
    let s = english();
    let mut at_top = Tree::new(1, Kind::Row).unwrap();
    for id in [3, 4, 5] {
        let button = Node::new(id, Kind::Button).label("Open").grow(1);
        at_top.add(1, button).unwrap()
    }
    let mut at_bar = Tree::new(1, Kind::Split(500)).unwrap();
    for id in [8, 9] {
        at_bar.add(1, Node::new(id, Kind::Column)).unwrap()
    }
    at_bar
        .add(8, Node::new(3, Kind::Label).label("Orders"))
        .unwrap();
    at_bar
        .add(8, Node::new(4, Kind::Button).label("Open"))
        .unwrap();
    for (mut t, high) in [(at_top, 26), (at_bar, 160)] {
        t.layout(301, high, 1, &s).unwrap();
        let (names, _) = read(&t);
        t.point(&names, &[at(2, names.number(4).unwrap(), None)]);
        let (r, places) = (t.nodes[&4].rect, t.number_places(&s, 1));
        assert_eq!(layout::clip(r, places[0]), places[0]);
        assert_eq!(places[0].x + places[0].w as i32, r.x + r.w as i32);
    }
}
/// The narrow choice needs its number outside. The wider ones can use
/// the space after the focus outline. Taking focus never moves the number.
#[test]
fn the_focus_of_a_choice_misses_its_number() {
    for s in [english(), arabic()] {
        for scale in [1, 2] {
            for kind in [Kind::Checkbox, Kind::Radio] {
                for width in [42, 51, 52, 90] {
                    let mut t = Tree::new(1, Kind::Row).unwrap();
                    t.add(1, Node::new(2, kind).min(width, 22)).unwrap();
                    t.layout(width, 80, scale, &s).unwrap();
                    let (names, _) = read(&t);
                    assert_eq!(
                        t.point(&names, &[at(1, names.number(2).unwrap(), None)]),
                        [1]
                    );
                    let b = t.number_places(&s, scale)[0];
                    let inside = layout::clip(t.nodes[&2].rect, b) == b;
                    assert_eq!(inside, width >= 51);
                    let by = i32::from(scale);
                    let area = Rect::new(b.x * by, b.y * by, b.w * by as u32, b.h * by as u32);
                    let number = |t: &Tree| part(t, &picture(t, &s, scale), scale, area);
                    let before = number(&t);
                    t.focus(2).unwrap();
                    assert_eq!(t.number_places(&s, scale)[0], b);
                    assert!(
                        before == number(&t),
                        "{kind:?} {width} {scale} rtl={}",
                        s.locale.rtl()
                    );
                }
            }
        }
    }
}

/// Its number is in its own place if the words leave room, also if there is some outside.
#[test]
fn the_number_of_a_wide_choice_is_inside() {
    let s = english();
    let mut t = Tree::new(1, Kind::Row).unwrap();
    let wide = Node::new(4, Kind::Checkbox).label("Paid").min(150, 22);
    t.add(1, wide).unwrap();
    t.layout(301, 160, 1, &s).unwrap();
    let (names, _) = read(&t);
    t.point(&names, &[at(2, names.number(4).unwrap(), None)]);
    let (r, places) = (t.nodes[&4].rect, t.number_places(&s, 1));
    assert_eq!(places[0].x + places[0].w as i32, r.x + r.w as i32);
}
#[test]
fn the_picture_is_new_where_a_number_comes_and_goes() {
    let s = english();
    let mut t = beside(60, 60, false, Kind::Button);
    t.layout(301, 160, 1, &s).unwrap();
    let (names, _) = read(&t);
    let marks = [at(2, names.number(4).unwrap(), None)];
    let mut place = EMPTY;
    for marks in [&marks[..], &[]] {
        t.take_damage();
        t.point(&names, marks);
        place = t.number_places(&s, 1).first().copied().unwrap_or(place);
        assert_eq!(layout::clip(t.take_damage().unwrap(), place), place);
    }
}
#[test]
fn from_right_to_left_a_number_covers_no_letter_either() {
    let s = arabic();
    for (first, end) in [(100, false), (100, true), (12, false)] {
        let build = |names: Id| {
            let mut t = window(Orders::new(1..=4), Picked::default(), None);
            let mut columns = columns();
            (columns[0].width, columns[0].grow, columns[0].end) = (first, 0, end);
            (columns[1].grow, columns[1].end) = (1, false);
            columns.iter_mut().for_each(|column| column.key += names);
            t.table(2, columns, Orders::new(1..=4), Picked::default(), None)
                .unwrap();
            t.layout(301, 160, 1, &s).unwrap();
            mark_rows(&mut t, &[(12, 2)]);
            t
        };
        let t = build(0);
        let place = t.nodes[&2].shown_rows().nth(1).unwrap().1;
        text_beside_number(&t, &build(70), &s, place, 1);
    }
    for quiet in [false, true] {
        let build = |label: &str| {
            let mut t = Tree::new(1, Kind::Column).unwrap();
            t.add(1, Node::new(2, Kind::List).grow(1).quiet(quiet))
                .unwrap();
            t.items(2, &[(1, label)]).unwrap();
            t.layout(301, 160, 1, &s).unwrap();
            mark_rows(&mut t, &[(12, 1)]);
            t
        };
        let t = build("Order of a customer with a very long name that has no room here at all");
        let place = t.nodes[&2].rows_in_place().next().unwrap().2;
        text_beside_number(&t, &build(""), &s, place, 1);
    }
}
/// The keys belong to the table: another one can have the same.
#[test]
fn a_mark_is_at_the_row_of_its_own_table() {
    let s = english();
    let mut t = Tree::new(1, Kind::Column).unwrap();
    for id in [2, 3] {
        t.add(1, Node::new(id, Kind::Table).grow(1)).unwrap();
        t.table(id, columns(), Orders::new(1..=3), Picked::default(), None)
            .unwrap()
    }
    t.layout(301, 240, 1, &s).unwrap();
    let (names, _) = read(&t);
    for (marked, other) in [(2, 3), (3, 2)] {
        let marks = [at(1, names.number(marked).unwrap(), Some(2))];
        assert_eq!(t.point(&names, &marks), [1]);
        let red = |id| red(&t, &s, t.nodes[&id].rect);
        assert!(red(marked) > 0);
        assert_eq!(red(other), 0);
    }
}
/// Of a thing that is higher than its area the top can be out of view, and the number is not.
#[test]
fn the_number_of_a_high_element_stays_in_view() {
    let s = english();
    for left in [0, 60] {
        let mut t = Tree::new(1, Kind::Column).unwrap();
        t.add(1, Node::new(9, Kind::Scroll).grow(1)).unwrap();
        t.add(9, Node::new(8, Kind::Row)).unwrap();
        t.add(8, Node::new(7, Kind::Column).min(left, 10)).unwrap();
        t.add(
            8,
            Node::new(2, Kind::Label)
                .label("Paper")
                .min(100, 900)
                .grow(1),
        )
        .unwrap();
        t.layout(301, 160, 1, &s).unwrap();
        let (names, _) = read(&t);
        t.point(&names, &[at(3, names.number(2).unwrap(), None)]);
        for down in [0, 5, 10, 100] {
            t.wheel(150, 60, down);
            again(&mut t, &s);
            t.light(3, true);
            again(&mut t, &s);
            let n = &t.nodes[&2];
            let place = t.number_places(&s, 1)[0];
            let high = Rect::new(place.x, n.clip.y, place.w, n.clip.h);
            assert_eq!(layout::clip(high, place), place, "{down}");
            assert_eq!(place.y, n.clip.y);
            // Beside it if there is room, and else inside.
            assert_eq!(place.x < n.rect.x, left > 0);
        }
    }
}
/// The box around an element is no other thing, and one beside it is.
#[test]
fn a_number_stands_in_the_box_of_its_element() {
    let s = english();
    let mut t = Tree::new(1, Kind::Row).unwrap();
    let well = |id| Node::new(id, Kind::Row).ground(Some(Ground::Well));
    t.add(1, Node::new(9, Kind::Column).min(40, 10)).unwrap();
    t.add(1, well(8).grow(1)).unwrap();
    t.add(8, Node::new(7, Kind::Column).min(40, 10)).unwrap();
    t.add(8, Node::new(4, Kind::Button).label("Send")).unwrap();
    // The button beside the empty box has no room at its left.
    t.add(1, well(6).min(40, 60)).unwrap();
    t.add(1, Node::new(5, Kind::Button).label("Open")).unwrap();
    t.add(1, Node::new(3, Kind::Column).min(40, 10)).unwrap();
    t.layout(301, 160, 1, &s).unwrap();
    let (names, _) = read(&t);
    let marks = [
        at(1, names.number(4).unwrap(), None),
        at(2, names.number(5).unwrap(), None),
    ];
    t.point(&names, &marks);
    let places = t.number_places(&s, 1);
    let end = |r: Rect| r.x + r.w as i32;
    assert_eq!(end(places[0]), t.nodes[&4].rect.x);
    assert_eq!(places[1].x, end(t.nodes[&5].rect));
}
/// With only its last pixels in view the number is cut off with it, and does not go on below it.
#[test]
fn the_number_of_a_high_element_ends_with_it() {
    let s = english();
    let mut t = Tree::new(1, Kind::Column).unwrap();
    t.add(1, Node::new(9, Kind::Scroll).grow(1)).unwrap();
    t.add(9, Node::new(8, Kind::Column)).unwrap();
    t.add(8, Node::new(2, Kind::Label).label("Paper").min(100, 300))
        .unwrap();
    t.add(8, Node::new(7, Kind::Column).min(100, 300)).unwrap();
    t.layout(301, 160, 1, &s).unwrap();
    let (names, _) = read(&t);
    t.point(&names, &[at(3, names.number(2).unwrap(), None)]);
    t.nodes.get_mut(&9).unwrap().scroll = 295;
    t.invalidate(9);
    again(&mut t, &s);
    let r = t.nodes[&2].rect;
    assert_eq!(r.y, -295);
    let place = t.number_places(&s, 1)[0];
    assert_eq!(place.y + place.h as i32, r.y + r.h as i32);
}
#[test]
fn a_custom_drawing_has_no_space_for_a_number_inside_it() {
    let s = english();
    for left in [0, 60] {
        let mut t = Tree::new(1, Kind::Row).unwrap();
        t.add(1, Node::new(7, Kind::Column).min(left, 10)).unwrap();
        t.add(1, Node::new(2, Kind::Canvas).min(100, 160).grow(1))
            .unwrap();
        t.layout(301, 160, 1, &s).unwrap();
        let (names, _) = read(&t);
        t.point(&names, &[at(3, names.number(2).unwrap(), None)]);
        t.light(3, false);
        assert_eq!(red(&t, &s, t.nodes[&2].clip), 0);
        assert_eq!(t.number_places(&s, 1).len(), usize::from(left > 0));
    }
}
#[test]
fn a_hidden_duplicate_retires_a_visible_mark_without_a_highlight() {
    let s = english();
    for rebuild in [true, false] {
        let mut t = window(Orders::new(1..=12), Picked::default(), None);
        fit(&mut t, 3, 0, &s);
        assert_eq!(mark_rows(&mut t, &[(1, 2)]), [1]);
        assert_eq!(marked(&t, &s), [2]);
        change(&mut t, rebuild, (1..=11).chain([2]), &s);
        assert_eq!(marked(&t, &s), []);
        change(&mut t, rebuild, 1..=12, &s);
        assert_eq!(marked(&t, &s), []);
    }
}
#[test]
fn a_hidden_duplicate_has_no_mark() {
    let s = english();
    let mut t = window(Orders::new([1, 2, 3, 4, 5, 6, 2]), Picked::default(), None);
    fit(&mut t, 3, 0, &s);
    assert_eq!(mark_rows(&mut t, &[(1, 2), (2, 3)]), [2]);
    assert_eq!(marked(&t, &s), [3]);
}
#[test]
fn a_duplicate_after_a_rebuild_ends_the_mark() {
    let s = english();
    for rebuild in [true, false] {
        let mut t = window(Orders::new(1..=5), Picked::default(), None);
        fit(&mut t, 8, 0, &s);
        assert_eq!(mark_rows(&mut t, &[(1, 2), (2, 3)]), [1, 2]);
        change(&mut t, rebuild, [1, 2, 3, 2, 5], &s);
        assert_eq!(marked(&t, &s), [3]);
        change(&mut t, rebuild, 1..=5, &s);
        assert_eq!(marked(&t, &s), [3]);
    }
}
#[test]
fn a_crowded_button_keeps_its_letters() {
    let s = english();
    for scale in [1, 2] {
        let mut t = beside(0, 0, true, Kind::Button);
        t.layout(301, 160, scale, &s).unwrap();
        let letters = |t: &mut Tree| {
            let r = on_the_screen(t.nodes[&4].rect, scale);
            let with = part(t, &picture(t, &s, scale), scale, r);
            let label = std::mem::take(&mut t.nodes.get_mut(&4).unwrap().label);
            let without = part(t, &picture(t, &s, scale), scale, r);
            t.nodes.get_mut(&4).unwrap().label = label;
            with.into_iter()
                .zip(without)
                .filter(|(a, b)| a != b)
                .count()
        };
        let before = letters(&mut t);
        assert!(before > 0);
        let (names, _) = read(&t);
        let accepted = t.point(&names, &[at(21, names.number(4).unwrap(), None)]);
        assert_eq!(letters(&mut t), before);
        assert_eq!(accepted, [21]);
        assert!(
            picture(&t, &s, scale)
                .iter()
                .any(|pixel| pixel & 0xffffff == seal(&s))
        );
        assert!(t.drawn().iter().any(|text| text == "21"));
    }
}
#[test]
fn the_tree_rejects_an_oversize_list() {
    let s = english();
    let mut t = window(Orders::new(1..=65), Picked::default(), None);
    fit(&mut t, 4, 0, &s);
    let list: Vec<_> = (1..=65u16).map(|k| (k, u64::from(k))).collect();
    assert!(mark_rows(&mut t, &list).is_empty());
    assert_eq!(marked(&t, &s), []);
}
#[test]
fn a_mark_waits_until_its_number_fits_the_row() {
    let s = english();
    for scale in [1, 2] {
        let mut t = window(Orders::new(1..=4), Picked::default(), None);
        t.layout(42, 160, scale, &s).unwrap();
        let plain = picture(&t, &s, scale);
        assert_eq!(mark_rows(&mut t, &[(65535, 2)]), [65535]);
        assert!(picture(&t, &s, scale) == plain);
        t.layout(301, 160, scale, &s).unwrap();
        picture(&t, &s, scale);
        assert!(t.drawn().iter().any(|text| text == "65535"));
    }
}

#[test]
fn a_row_number_waits_until_its_whole_width_is_visible() {
    for s in [english(), arabic()] {
        for scale in [1, 2] {
            for kind in [Kind::Table, Kind::List] {
                let mut t = Tree::new(1, Kind::Row).unwrap();
                t.add(1, Node::new(3, Kind::Column).min(287, 10)).unwrap();
                t.add(1, Node::new(2, kind).min(100, 120)).unwrap();
                if kind == Kind::Table {
                    t.table(2, columns(), Orders::new(1..=4), Picked::default(), None)
                        .unwrap();
                } else {
                    t.items(2, &[(1, "Order 1"), (2, "Order 2")]).unwrap();
                }
                t.layout(301, 160, scale, &s).unwrap();
                let n = &t.nodes[&2];
                assert_eq!((n.rect.w, n.clip.w), (100, 10));
                let plain = picture(&t, &s, scale);
                assert_eq!(mark_rows(&mut t, &[(12, 1)]), [12]);
                t.light(12, false);
                assert!(
                    picture(&t, &s, scale) == plain,
                    "{kind:?} {scale} rtl={}",
                    s.locale.rtl()
                );
                t.layout(401, 160, scale, &s).unwrap();
                picture(&t, &s, scale);
                assert!(t.drawn().iter().any(|text| text == "12"));
            }
        }
    }
}

#[test]
fn the_highlight_preserves_row_ink_at_minimum_spacing() {
    for mut s in [english(), arabic()] {
        Rc::make_mut(&mut s).theme.spacing = 2;
        for scale in [1, 2] {
            for kind in [Kind::Table, Kind::List] {
                let build = |words: &str| {
                    let mut t = Tree::new(1, Kind::Column).unwrap();
                    t.add(1, Node::new(2, kind).grow(1)).unwrap();
                    if kind == Kind::Table {
                        let rows = Orders::with(vec![(1, vec![words.to_owned()])], Version::new());
                        t.table(
                            2,
                            vec![column(NAME, "Name", 100, 1, true)],
                            rows,
                            Picked::default(),
                            None,
                        )
                        .unwrap();
                    } else {
                        t.items(2, &[(1, words)]).unwrap();
                    }
                    t.layout(150, 100, scale, &s).unwrap();
                    assert_eq!(mark_rows(&mut t, &[(12, 1)]), [12]);
                    t
                };
                let (mut t, mut blank) = (build("WgW"), build(""));
                // The only pixels that differ from a blank marked row belong to its letters.
                let ink = |t: &Tree, blank: &Tree| {
                    let pixels = picture(t, &s, scale);
                    let empty = picture(blank, &s, scale);
                    pixels
                        .into_iter()
                        .zip(empty)
                        .enumerate()
                        .filter(|(_, (a, b))| a != b)
                        .collect::<Vec<_>>()
                };
                let before = ink(&t, &blank);
                assert!(!before.is_empty());
                for tree in [&mut t, &mut blank] {
                    tree.light(12, false);
                }
                let after = ink(&t, &blank);
                assert!(
                    before == after,
                    "{kind:?} {scale} rtl={} {} to {} ink pixels",
                    s.locale.rtl(),
                    before.len(),
                    after.len()
                );
            }
        }
    }
}

/// The frame of the whole control must leave the caret, the last letter
/// of a row and any number on that row alone.
#[test]
fn the_control_frame_leaves_the_contents_intact() {
    for mut s in [english(), arabic()] {
        for gap in [2, 3, 4] {
            Rc::make_mut(&mut s).theme.spacing = gap;
            for scale in [1, 2] {
                for (kind, with_row) in [
                    (Kind::Table, false),
                    (Kind::Table, true),
                    (Kind::List, false),
                    (Kind::List, true),
                    (Kind::Field, false),
                    (Kind::Menu, false),
                ] {
                    let mut t = Tree::new(1, Kind::Row).unwrap();
                    t.add(1, Node::new(3, Kind::Column).min(40, 10)).unwrap();
                    t.add(1, Node::new(2, kind).grow(1).min(130, 80)).unwrap();
                    match kind {
                        Kind::Table => {
                            let rows = Orders::with(vec![(1, vec!["WgW".into()])], Version::new());
                            t.table(
                                2,
                                vec![column(NAME, "Name", 100, 1, true)],
                                rows,
                                Picked::default(),
                                None,
                            )
                            .unwrap();
                        }
                        Kind::List | Kind::Menu => t.items(2, &[(1, "WgW")]).unwrap(),
                        Kind::Field => t.focus(2).unwrap(),
                        _ => unreachable!(),
                    }
                    t.layout(250, 110, scale, &s).unwrap();
                    let (names, _) = read(&t);
                    let node = names.number(2).unwrap();
                    let mut marks = Vec::new();
                    if with_row {
                        marks.push(at(12, node, Some(1)));
                        assert_eq!(t.point(&names, &marks), [12]);
                    }
                    let by = i32::from(scale);
                    let r = t.nodes[&2].clip;
                    let inside = Rect::new(r.x * by, r.y * by, r.w * by as u32, r.h * by as u32);
                    let content = |t: &Tree| part(t, &picture(t, &s, scale), scale, inside);
                    let expected = content(&t);
                    marks.push(at(3, node, None));
                    assert_eq!(t.point(&names, &marks).last(), Some(&3));
                    for lit in [0, 3] {
                        t.light(lit, false);
                        let actual = content(&t);
                        assert!(t.drawn().iter().any(|text| text == "3"));
                        assert!(actual == expected, "{kind:?} {scale} {gap} {lit}");
                    }
                }
            }
        }
    }
}

#[test]
fn the_frame_leaves_the_progress_and_button_state_intact() {
    let s = english();
    for node in [
        Node::new(2, Kind::Progress).progress(1),
        Node::new(2, Kind::Button).label("Open").tab(Some(true)),
        Node::new(2, Kind::Button)
            .label("Apply")
            .default_button(true),
    ] {
        let mut t = Tree::new(1, Kind::Row).unwrap();
        t.add(1, Node::new(3, Kind::Column).min(40, 10)).unwrap();
        t.add(1, node.min(150, 30)).unwrap();
        t.layout(250, 80, 1, &s).unwrap();
        let r = t.nodes[&2].clip;
        let inside = |t: &Tree| part(t, &picture(t, &s, 1), 1, r);
        let before = inside(&t);
        let (names, _) = read(&t);
        assert_eq!(
            t.point(&names, &[at(7, names.number(2).unwrap(), None)]),
            [7]
        );
        for lit in [0, 7] {
            t.light(lit, false);
            assert!(inside(&t) == before);
            assert!(t.drawn().iter().any(|text| text == "7"));
        }
    }
}

/// The labels belong to the field, but each can be named on its own.
#[test]
fn the_field_chip_and_remove_button_can_each_have_a_mark() {
    for s in [english(), arabic()] {
        for scale in [1, 2] {
            let mut t = Tree::new(1, Kind::Row).unwrap();
            t.add(1, Node::new(3, Kind::Column).min(40, 10)).unwrap();
            t.add(1, Node::new(2, Kind::Field).label("To").grow(1))
                .unwrap();
            t.add(2, Node::new(4, Kind::Chip).label("Paper")).unwrap();
            t.add(4, Node::new(5, Kind::Remove).label("Remove Paper"))
                .unwrap();
            t.set_value(2, "WgW").unwrap();
            t.layout(301, 110, scale, &s).unwrap();
            for focus in [2, 4] {
                t.focus(focus).unwrap();
                t.layout(301, 110, scale, &s).unwrap();
                let (names, _) = read(&t);
                t.point(&names, &[]);
                let before = picture(&t, &s, scale);
                let field = &t.nodes[&2];
                let typed = edit::place(field.text_place(), i32::from(s.theme.spacing), 0).0;
                let chip = t.nodes[&4].rect;
                let remove = t.nodes[&5].rect;
                let pixels = |r: Rect| {
                    let by = i32::from(scale);
                    Rect::new(r.x * by, r.y * by, r.w * by as u32, r.h * by as u32)
                };
                let hits = |t: &Tree| [chip, remove, typed].map(|r| t.hit(r.x + 1, r.y + 1));
                let original_hits = hits(&t);
                for id in [2, 4, 5] {
                    assert_eq!(
                        t.point(&names, &[at(12, names.number(id).unwrap(), None)]),
                        [12]
                    );
                    for light in [0, 12] {
                        t.light(light, false);
                        let px = picture(&t, &s, scale);
                        let places = t.number_places(&s, scale);
                        assert_eq!(places.len(), 1, "missing number for {id}");
                        assert!(t.drawn().iter().any(|text| text == "12"));
                        let protected = if id == 5 {
                            [typed, t.nodes[&4].chip_text(s.locale.rtl()), remove]
                        } else {
                            [typed, chip, remove]
                        };
                        for r in protected {
                            assert!(
                                part(&t, &before, scale, pixels(r))
                                    == part(&t, &px, scale, pixels(r)),
                                "covered {r:?} pointing at {id}"
                            );
                        }
                        let target = t.nodes[&id].rect;
                        let top = Rect::new(target.x, target.y - 1, target.w, 1);
                        let side = if s.locale.rtl() {
                            target.x + target.w as i32
                        } else {
                            target.x - 1
                        };
                        let edge = if id == 2 {
                            Rect::new(side, target.y, 1, target.h)
                        } else {
                            top
                        };
                        let ink = part(&t, &px, scale, pixels(edge));
                        assert!(
                            ink.iter().any(|pixel| pixel & 0xffffff == seal(&s)),
                            "missing frame for {id}"
                        );
                        if id == 5 {
                            let top = pixels(Rect::new(chip.x, chip.y, chip.w, 1));
                            assert!(part(&t, &before, scale, top) == part(&t, &px, scale, top));
                        }
                        assert_eq!(hits(&t), original_hits);
                        assert_eq!(t.focused(), Some(focus));
                    }
                }
                let marks = [(2, 11), (4, 12), (5, 13)]
                    .map(|(id, number)| at(number, names.number(id).unwrap(), None));
                assert_eq!(t.point(&names, &marks), [11, 12, 13]);
                let places = t.number_places(&s, scale);
                assert_eq!(places.len(), 3);
                for (i, p) in places.iter().enumerate() {
                    assert!(
                        places[..i]
                            .iter()
                            .all(|other| layout::clip(*other, *p) == EMPTY)
                    );
                }
            }
        }
    }
}

#[test]
fn a_mark_leaves_the_first_letter_of_a_label_intact() {
    for s in [english(), arabic()] {
        let mut t = Tree::new(1, Kind::Column).unwrap();
        t.add(1, Node::new(4, Kind::Label).label("Main Street"))
            .unwrap();
        t.layout(301, 160, 1, &s).unwrap();
        let (names, _) = read(&t);
        let plain = picture(&t, &s, 1);
        let r = t.nodes[&4].rect;
        let fg = sumi_gfx::Color::rgb(s.theme.face).premultiplied() & 0xffffff;
        assert_eq!(
            t.point(&names, &[at(21, names.number(4).unwrap(), None)]),
            [21]
        );
        for lit in [0, 21] {
            t.light(lit, false);
            let marked = picture(&t, &s, 1);
            let pixels = part(&t, &plain, 1, r)
                .into_iter()
                .zip(part(&t, &marked, 1, r));
            let letters: Vec<_> = pixels.filter(|(pixel, _)| pixel & 0xffffff != fg).collect();
            assert!(!letters.is_empty());
            assert!(letters.iter().all(|(a, b)| a == b));
            assert!(red(&t, &s, r) > 0);
        }
    }
}

#[test]
fn a_new_ambiguity_out_of_view_prevents_scrolling() {
    let s = english();
    for rebuild in [true, false] {
        let mut t = window(Orders::new(1..=12), Picked::default(), None);
        fit(&mut t, 3, 0, &s);
        assert_eq!(mark_rows(&mut t, &[(1, 8)]), [1]);
        change(&mut t, rebuild, (1..=11).chain([8]), &s);
        let before = t.nodes[&2].scroll;
        t.light(1, true);
        again(&mut t, &s);
        assert_eq!(t.nodes[&2].scroll, before);
        change(&mut t, rebuild, 1..=12, &s);
        t.light(1, true);
        again(&mut t, &s);
        assert_eq!(t.nodes[&2].scroll, before);
    }
}
#[test]
fn a_table_with_only_private_columns_offers_no_row() {
    let s = english();
    let mut t = window(Orders::new(1..=5), Picked::default(), None);
    fit(&mut t, 8, 0, &s);
    assert_eq!(mark_rows(&mut t, &[(1, 2)]), [1]);
    let (names, _) = read(&t);
    let mut private = columns();
    for c in &mut private {
        c.private = true;
    }
    t.table(2, private, Orders::new(1..=5), Picked::default(), None)
        .unwrap();
    again(&mut t, &s);
    assert_eq!(marked(&t, &s), []);
    assert!(
        t.point(&names, &[at(1, names.number(2).unwrap(), Some(2))])
            .is_empty()
    );
}

/// A number below is whole, starts at the leading edge and leaves the neighbours alone.
#[test]
fn a_crowded_mark_needs_a_whole_space_below() {
    for s in [english(), arabic()] {
        for scale in [1, 2] {
            let mut t = beside(0, 0, true, Kind::Button);
            t.layout(301, 160, scale, &s).unwrap();
            let plain = picture(&t, &s, scale);
            let r = t.nodes[&4].rect;
            let (names, _) = read(&t);
            t.point(&names, &[at(21, names.number(4).unwrap(), None)]);
            let below = outside(&t, &s, scale).unwrap();
            assert_eq!(below.y, r.y + r.h as i32);
            assert_eq!(below.x, r.x + s.locale.leading(r.w, below.w, 0) as i32);
            assert!(t.drawn().iter().any(|text| text == "21"));
            for lit in [0, 21] {
                t.light(lit, false);
                let marked = picture(&t, &s, scale);
                for id in [5, 6, 9] {
                    let r = on_the_screen(t.nodes[&id].rect, scale);
                    assert!(part(&t, &plain, scale, r) == part(&t, &marked, scale, r));
                }
            }
            // With even one point missing, neither a cut number nor a frame alone.
            let short = below.y as u32 + below.h - 1;
            t.layout(301, short, scale, &s).unwrap();
            assert!(t.number_places(&s, scale).is_empty());
            assert!(
                picture(&t, &s, scale) == plain[..(301 * short * u32::from(scale).pow(2)) as usize]
            );
            t.layout(301, short + 1, scale, &s).unwrap();
            assert_eq!(outside(&t, &s, scale), Some(below));
        }
    }
}

/// Enough for the number beside the whole name, if the name is no longer centred.
#[test]
fn a_button_can_use_spare_padding_for_its_number() {
    for s in [english(), arabic()] {
        for scale in [1, 2] {
            let mut t = Tree::new(1, Kind::Row).unwrap();
            for id in [3, 4, 5] {
                t.add(1, Node::new(id, Kind::Button).label("Send").min(64, 25))
                    .unwrap();
            }
            t.layout(301, 25, scale, &s).unwrap();
            let r = t.nodes[&4].rect;
            let (names, _) = read(&t);
            // A strip containing just the name, including the antialiasing of every letter.
            let name = |t: &Tree| {
                let px = picture(t, &s, scale);
                let by = i32::from(scale);
                let mut strip = Vec::new();
                let face = sumi_gfx::Color::rgb(s.theme.face).premultiplied() & 0xffffff;
                let mut columns = (r.x + 4) * by..(r.x + r.w as i32 - 4) * by;
                if let Some(number) = t.number_places(&s, scale).first() {
                    if s.locale.rtl() {
                        columns.start = (number.x + number.w as i32) * by;
                    } else {
                        columns.end = number.x * by;
                    }
                }
                for x in columns {
                    let area = Rect::new(x, (r.y + 4) * by, 1, (r.h - 8) * by as u32);
                    let column = part(t, &px, scale, area);
                    if column.iter().any(|pixel| pixel & 0xffffff != face) {
                        strip.push(column);
                    }
                }
                strip
            };
            let plain = name(&t);
            assert!(!plain.is_empty());
            t.point(&names, &[at(21, names.number(4).unwrap(), None)]);
            for lit in [0, 21] {
                t.light(lit, false);
                assert_eq!(t.number_places(&s, scale).len(), 1);
                assert!(name(&t) == plain);
                assert_eq!(t.nodes[&4].rect, r);
            }
        }
    }
}
