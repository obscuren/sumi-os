//! What a person does with the marks in a text, with the mouse alone and with the keys alone.
use super::{pointer_input::*, *};
use crate::keys::*;
use std::cell::RefCell;
use sumi_proto::window::{BUTTON, COMMIT_TEXT, KEY, LEAVE, LocalInput, MOTION};

type Said = Rc<RefCell<Vec<(u16, Touch)>>>;
const TEXT: &str = "Not paid: Order 1042 and Order 1043, see also ";

fn part(words: &str, number: u16) -> (Range<usize>, Style) {
    let start = TEXT.find(words).unwrap();
    (start..start + words.len(), Style::Mark(number))
}
/// A text with three marks, the last one a number alone, above a field and a button.
fn window(shows: State<bool>) -> (Scene, Said) {
    let said = Said::default();
    let hears = said.clone();
    let typed = State::new(String::new());
    let mut scene = Scene::new(move |_| {
        let said = hears.clone();
        let text = Rich {
            text: TEXT.into(),
            spans: [
                part("Order 1042", 1),
                part("Order 1043", 2),
                (TEXT.len()..TEXT.len(), Style::Mark(3)),
            ]
            .into(),
        };
        let heard = move |number, touch| said.borrow_mut().push((number, touch));
        let mut all = vec![];
        if shows.get() {
            all.push(Paragraph::rich(text).label("Answer").key(1).on_mark(heard))
        }
        all.push(TextEditor::new(typed.binding()).key(2));
        all.push(Button::new("Go", || {}).key(3));
        Column::new(all)
    });
    show(&mut scene);
    (scene, said)
}
fn shown() -> (Scene, Said) {
    window(State::new(true))
}
fn heard(said: &Said) -> Vec<(u16, Touch)> {
    said.take()
}
/// A point on each mark, by its number.
fn on(scene: &Scene, number: u16) -> (i32, i32) {
    let all = (0..200).flat_map(|y| (0..300).map(move |x| (x, y)));
    let mut its = all.filter(|(x, y)| {
        let found = scene.tree.mark_under(*x, *y);
        found.is_some_and(|(_, mark)| mark.number == number)
    });
    let (x, y) = its.next().expect("a mark");
    (x + 3, y + 3)
}
fn moved(at: (i32, i32)) -> LocalInput {
    event(MOTION, 0, 0, at)
}
fn button(down: i32, at: (i32, i32)) -> LocalInput {
    event(BUTTON, 1, down, at)
}

#[test]
fn a_second_press_cannot_follow_a_reference_that_changed_in_one_batch() {
    let number = State::new(1);
    let shown = number.clone();
    let mut scene = Scene::new(move |_| {
        let text = Rich {
            text: TEXT.into(),
            spans: [part("Order 1042", shown.get())].into(),
        };
        let next = shown.clone();
        Paragraph::rich(text).key(1).on_mark(move |_, touch| {
            if touch == Touch::Press {
                next.set(2);
            }
        })
    });
    show(&mut scene);
    let at = on(&scene, 1);
    let events = [1, 0, 1, 0].map(|down| button(down, at)).to_vec();
    let look = scene.look_at(&events);
    let last = scene.dispatch_seen(events, vec![], look).unwrap();
    assert_eq!(number.get(), 2);
    assert!(last.left_out);
}

#[test]
fn a_copy_has_no_number() {
    let (mut scene, _) = shown();
    let id = scene.id(1).unwrap();
    scene.focus(id).unwrap();
    scene.key(A, SUPER, false);
    let copy = Responder::new(&scene, false, false).unwrap().selection;
    assert_eq!(copy, TEXT);
    // By the pointer over all of it, too.
    scene.key(LEFT, 0, false);
    show(&mut scene);
    let r = scene.tree.bounds(id).unwrap();
    let end = (r.x + r.w as i32 - 1, r.y + r.h as i32 - 1);
    for e in [button(1, (r.x, r.y)), moved(end), button(0, end)] {
        receive(&mut scene, vec![e]);
        show(&mut scene)
    }
    let copy = Responder::new(&scene, false, false).unwrap().selection;
    assert_eq!(copy.trim_end(), TEXT.trim_end())
}
#[test]
fn tab_goes_through_the_marks() {
    let (mut scene, said) = shown();
    scene.focus(scene.id(3).unwrap()).unwrap();
    for number in 1..=3 {
        scene.key(TAB, 0, false);
        assert_eq!(scene.focused(), scene.id(1));
        let mut wanted = vec![(number, Touch::Over)];
        if number > 1 {
            wanted.insert(0, (number - 1, Touch::Out))
        }
        assert_eq!(heard(&said), wanted);
        for key in [RETURN, SPACE] {
            // With another key held it is a shortcut, or a Return in some other text.
            for held in [SHIFT, CTRL, SUPER, ALT, SHIFT | CTRL] {
                scene.key(key, held, false);
                assert_eq!(heard(&said), [], "{held}")
            }
            scene.key(key, 0, false);
            // A key that is held presses once.
            scene.key(key, 0, true);
            assert_eq!(heard(&said), [(number, Touch::Press)])
        }
    }
    scene.key(TAB, 0, false);
    assert_eq!(scene.focused(), scene.id(2));
    assert_eq!(heard(&said), [(3, Touch::Out)]);
    scene.key(TAB, SHIFT, false);
    assert_eq!(heard(&said), [(3, Touch::Over)])
}
#[test]
fn leaving_a_mark_by_key_or_by_focus_says_out_at_once() {
    use Touch::*;
    let (mut scene, said) = shown();
    let button = scene.id(3).unwrap();
    scene.focus(button).unwrap();
    scene.key(TAB, 0, false);
    scene.key(RIGHT, 0, false);
    assert_eq!(heard(&said), [(1, Over), (1, Out)]);
    scene.key(TAB, 0, false);
    scene.focus(button).unwrap();
    assert_eq!(heard(&said), [(1, Over), (1, Out)]);
    scene.key(TAB, 0, false);
    scene.close();
    scene.close();
    scene.key(RETURN, 0, false);
    assert_eq!(heard(&said), [(1, Over), (1, Out)])
}
#[test]
fn hover_and_focus_say_the_same() {
    use Touch::*;
    let (mut scene, said) = shown();
    let points: Vec<_> = (1..=3).map(|number| on(&scene, number)).collect();
    let mut hovered = Vec::new();
    for at in points.iter().copied().chain([(290, 150)]) {
        receive(&mut scene, vec![moved(at)]);
        // More of the same is nothing new.
        receive(&mut scene, vec![moved((at.0 + 1, at.1))]);
        show(&mut scene);
        hovered.extend(heard(&said))
    }
    scene.focus(scene.id(3).unwrap()).unwrap();
    for _ in 0..4 {
        scene.key(TAB, 0, false)
    }
    let focused = heard(&said);
    let all = [
        (1, Over),
        (1, Out),
        (2, Over),
        (2, Out),
        (3, Over),
        (3, Out),
    ];
    assert_eq!(hovered, all);
    assert_eq!(focused, all);
    // With both on one mark it is over once. On two the pointer counts, and then the focus again.
    scene.focus(scene.id(3).unwrap()).unwrap();
    scene.key(TAB, 0, false);
    receive(&mut scene, vec![moved(points[0])]);
    assert_eq!(heard(&said), [(1, Over)]);
    receive(&mut scene, vec![moved(points[1])]);
    assert_eq!(heard(&said), [(1, Out), (2, Over)]);
    scene.key(RETURN, 0, false);
    assert_eq!(heard(&said), [(1, Press)]);
    receive(&mut scene, vec![event(MOTION, LEAVE, 0, points[1])]);
    assert_eq!(heard(&said), [(2, Out), (1, Over)]);
    // The pointer can enter a window covering this one at the place of another mark.
    receive(
        &mut scene,
        vec![moved(points[1]), event(MOTION, LEAVE, 0, points[2])],
    );
    assert_eq!(heard(&said), [(1, Out), (2, Over), (2, Out), (1, Over)])
}
#[test]
fn a_click_presses_and_a_drag_selects() {
    use Touch::*;
    let (mut scene, said) = shown();
    let (one, two) = (on(&scene, 1), on(&scene, 2));
    receive(&mut scene, vec![button(1, one)]);
    assert_eq!(heard(&said), [(1, Over)]);
    show(&mut scene);
    receive(&mut scene, vec![button(0, one)]);
    assert_eq!(heard(&said), [(1, Press)]);
    // The text has the keys, so what is typed next goes to the field.
    assert_eq!(scene.focused(), scene.id(1));
    assert!(scene.tree.focused_mark().is_none());
    // Up on another mark, or beside them.
    for end in [two, (290, 150)] {
        receive(&mut scene, vec![button(1, one), moved(end), button(0, end)]);
        assert!(heard(&said).iter().all(|its| its.1 != Press))
    }
    // From one letter of a mark to another one of the same.
    let (from, to) = ((one.0 + 30, one.1), (one.0 + 60, one.1));
    receive(&mut scene, vec![button(1, from), moved(to), button(0, to)]);
    assert!(heard(&said).iter().all(|its| its.1 != Press));
    assert!(!scene.selection(scene.id(1).unwrap()).unwrap().is_empty())
}
/// A paragraph can accept typing, but a mark in it is a button even then.
#[test]
fn behind_a_lost_paste_no_mark_is_pressed() {
    let said = Said::default();
    let hears = said.clone();
    let mut scene = Scene::new(move |_| {
        let said = hears.clone();
        let text = Rich {
            text: "Order 1042".into(),
            spans: [(0..10, Style::Mark(1))].into(),
        };
        Paragraph::rich(text)
            .on_text(|_| {})
            .on_mark(move |number, touch| said.borrow_mut().push((number, touch)))
    });
    show(&mut scene);
    let one = on(&scene, 1);
    scene.paste_lost();
    receive(
        &mut scene,
        vec![
            event(KEY, TAB, 1, (0, 0)),
            event(KEY, RETURN, 1, (0, 0)),
            event(KEY, SPACE, 1, (0, 0)),
            button(1, one),
            button(0, one),
        ],
    );
    assert_eq!(heard(&said), [(1, Touch::Over)]);
    scene.picture_sent();
    scene.picture_ended(true, 1);
    let later = |down| LocalInput {
        time_ns: 1 + sumi_window::hold::LOOK_NS,
        ..button(down, one)
    };
    receive(&mut scene, vec![later(1), later(0)]);
    assert_eq!(heard(&said), [(1, Touch::Press)])
}
/// Between two numbers alone is no letter, so to go from one to the other selects nothing. They are two also
/// if they have the same number.
#[test]
fn up_on_another_number_is_no_press() {
    for second in [2, 1] {
        let said = Said::default();
        let hears = said.clone();
        let mut scene = Scene::new(move |_| {
            let said = hears.clone();
            let text = Rich {
                text: "Paid".into(),
                spans: [(4..4, Style::Mark(1)), (4..4, Style::Mark(second))].into(),
            };
            Paragraph::rich(text)
                .on_mark(move |number, touch| said.borrow_mut().push((number, touch)))
        });
        show(&mut scene);
        let one = on(&scene, 1);
        let two = (one.0 + 21, one.1);
        receive(&mut scene, vec![button(1, one), moved(two), button(0, two)]);
        let all = [(1, Touch::Over), (1, Touch::Out), (second, Touch::Over)];
        assert_eq!(heard(&said), all);
        receive(&mut scene, vec![button(1, two), button(0, two)]);
        assert_eq!(heard(&said), [(second, Touch::Press)])
    }
}
/// The menu covers what is under it, so the pointer is on the menu and not on the mark.
#[test]
fn under_an_open_menu_no_mark_is_over() {
    use Touch::*;
    let (mut scene, said) = shown();
    let one = on(&scene, 1);
    let second = |down| event(BUTTON, 2, down, one);
    receive(&mut scene, vec![moved(one)]);
    assert_eq!(heard(&said), [(1, Over)]);
    receive(&mut scene, vec![second(1), second(0)]);
    show(&mut scene);
    assert!(scene.popup.is_some());
    assert_eq!(heard(&said), [(1, Out)]);
    receive(&mut scene, vec![moved((one.0 + 2, one.1 + 2))]);
    show(&mut scene);
    assert_eq!(heard(&said), []);
    scene.key(ESCAPE, 0, false);
    show(&mut scene);
    assert!(scene.popup.is_none());
    assert_eq!(heard(&said), [(1, Over)])
}
/// The marks of a text with a version count only as the person saw them, from the press to the release.
#[test]
fn a_click_is_for_the_version_that_was_shown() {
    let version = State::new(1);
    let said = Said::default();
    let (now, hears) = (version.clone(), said.clone());
    let mut scene = Scene::new(move |_| {
        let said = hears.clone();
        let text = Rich {
            text: "Order 1042".into(),
            spans: [(0..10, Style::Mark(1))].into(),
        };
        let text = Paragraph::rich(text).key(1).only_as_shown(now.get());
        text.on_mark(move |number, touch| said.borrow_mut().push((number, touch)))
    });
    let presses = |said: &Said| {
        heard(said)
            .iter()
            .filter(|its| its.1 == Touch::Press)
            .count()
    };
    show(&mut scene);
    let one = on(&scene, 1);
    receive(&mut scene, vec![button(1, one), button(0, one)]);
    assert_eq!(presses(&said), 1);
    // It changes while the button is down.
    scene.first = None;
    receive(&mut scene, vec![button(1, one)]);
    version.set(2);
    show(&mut scene);
    receive(&mut scene, vec![button(0, one)]);
    assert_eq!(presses(&said), 0);
    // Seeing the first version again does not restore a click that was called off.
    scene.first = None;
    receive(&mut scene, vec![button(1, one)]);
    version.set(1);
    show(&mut scene);
    version.set(2);
    show(&mut scene);
    receive(&mut scene, vec![button(0, one)]);
    assert_eq!(presses(&said), 0);
    // It has changed, and no picture shows that yet.
    version.set(3);
    scene.first = None;
    receive(&mut scene, vec![button(1, one), button(0, one)]);
    assert_eq!(presses(&said), 0);
    show(&mut scene);
    // Else it would be a double click, which selects the word.
    scene.first = None;
    receive(&mut scene, vec![button(1, one), button(0, one)]);
    assert_eq!(presses(&said), 1);
    // The same version check applies to Return and Space before a new picture.
    scene.key(TAB, 0, false);
    version.set(4);
    for key in [RETURN, SPACE] {
        scene.key(key, 0, false)
    }
    assert_eq!(presses(&said), 0);
    show(&mut scene);
    scene.key(RETURN, 0, false);
    assert_eq!(presses(&said), 1)
}
/// The wheel and the pointer can move before the next picture. The mark that was there is not over in between.
#[test]
fn after_the_wheel_the_mark_is_the_one_that_is_there_now() {
    use Touch::*;
    let said = Said::default();
    let hears = said.clone();
    let mut scene = Scene::new(move |_| {
        let said = hears.clone();
        let text = "Order\n".repeat(60);
        let spans: Vec<_> = (0..60)
            .map(|n| (n * 6..n * 6 + 5, Style::Mark(n as u16)))
            .collect();
        let text = Rich {
            text: text.into(),
            spans: spans.into(),
        };
        let text = Paragraph::rich(text)
            .on_mark(move |number, touch| said.borrow_mut().push((number, touch)));
        Scroll::new(text)
    });
    show(&mut scene);
    let (x, y) = on(&scene, 2);
    let wheel = event(MOTION, sumi_proto::window::SCROLL, 5, (x, y + 90));
    receive(&mut scene, vec![wheel, moved((x, y))]);
    show(&mut scene);
    let there = scene.tree.mark_under(x, y).unwrap().1.number;
    assert!(there > 2);
    let heard = heard(&said);
    assert_eq!(heard.last(), Some(&(there, Over)));
    assert!(!heard.contains(&(2, Over)), "{heard:?}")
}
/// The text goes or moves, and the pointer stays where it is.
#[test]
fn a_mark_that_goes_is_out() {
    use Touch::*;
    let shows = State::new(true);
    let (mut scene, said) = window(shows.clone());
    let one = on(&scene, 1);
    receive(&mut scene, vec![moved(one)]);
    receive(&mut scene, vec![button(1, one)]);
    shows.set(false);
    show(&mut scene);
    receive(&mut scene, vec![button(0, one)]);
    assert_eq!(heard(&said), [(1, Over), (1, Out)]);
    shows.set(true);
    show(&mut scene);
    assert_eq!(heard(&said), [(1, Over)]);
    scene.close();
    assert_eq!(heard(&said), [(1, Out)])
}
/// The app changes its window when it hears of a mark. That shows without more input.
#[test]
fn what_the_app_does_on_a_touch_is_in_the_next_picture() {
    let lit = State::new(0);
    let (now, sets) = (lit.clone(), lit.clone());
    let moves = State::new(true);
    let above = moves.clone();
    let mut scene = Scene::new(move |_| {
        let sets = sets.clone();
        let text = Rich {
            text: "Order 1042".into(),
            spans: [(0..10, Style::Mark(1))].into(),
        };
        let text = Paragraph::rich(text).on_mark(move |_, touch| match touch {
            Touch::Over => sets.set(1),
            Touch::Out => sets.set(0),
            Touch::Press => (),
        });
        let mut all = vec![text.key(1), Text::new(format!("lit {}", now.get())).key(2)];
        if above.get() {
            all.insert(0, Text::new("above").key(3))
        }
        Column::new(all)
    });
    show(&mut scene);
    receive(&mut scene, vec![moved((5, 3))]);
    assert_eq!(lit.get(), 0);
    moves.set(false);
    show(&mut scene);
    assert_eq!(lit.get(), 1);
    assert!(scene.tree.drawn().contains(&"lit 1".into()))
}
/// A letter goes to the field, and a Space to the mark, as with a button.
#[test]
fn a_space_presses_the_mark_and_a_letter_is_typed() {
    let (mut scene, said) = shown();
    scene.focus(scene.id(2).unwrap()).unwrap();
    scene.key(TAB, SHIFT, false);
    heard(&said);
    let typed = |scene: &mut Scene, code: u16, mods: u16, text: &str| {
        let mut key = event(KEY, code, 1, (0, 0));
        key.mods = mods;
        key.position = None;
        let edit = sumi_proto::window::Edit {
            index: 0,
            kind: COMMIT_TEXT,
            text: text.into(),
        };
        scene.dispatch_input(vec![key], vec![edit]).unwrap();
        show(scene)
    };
    typed(&mut scene, SPACE, 0, " ");
    assert_eq!(heard(&said), [(3, Touch::Press)]);
    typed(&mut scene, SPACE, SHIFT, " ");
    assert_eq!(scene.focused(), scene.id(2));
    assert_eq!(scene.tree.value(scene.id(2).unwrap()), Some(" "));
    assert_eq!(heard(&said), [(3, Touch::Out)]);
    scene.key(TAB, SHIFT, false);
    assert_eq!(heard(&said), [(3, Touch::Over)]);
    typed(&mut scene, 23, 0, "t");
    assert_eq!(scene.focused(), scene.id(2));
    assert_eq!(scene.tree.value(scene.id(2).unwrap()), Some(" t"));
    assert_eq!(heard(&said), [(3, Touch::Out)])
}

/// A number may be next to another one or contain another mark in its words.
#[test]
fn the_middle_of_a_described_button_presses_that_reference() {
    use crate::semantics::{Role, Surface};
    for inner in [0..9, 4..9, 4..4] {
        let said = Said::default();
        let log = said.clone();
        let mut scene = Scene::new(move |_| {
            let log = log.clone();
            Paragraph::rich(Rich {
                text: "See Paper".into(),
                spans: [(0..9, Style::Mark(7)), (inner.clone(), Style::Mark(8))].into(),
            })
            .label("Answer")
            .on_mark(move |n, t| log.borrow_mut().push((n, t)))
        });
        show(&mut scene);
        let all = scene
            .describe(Surface {
                session: 1,
                generation: 1,
                window: 1,
            })
            .unwrap();
        let mut pressed = Vec::new();
        for b in all.nodes.iter().filter(|n| n.role == Role::Button) {
            scene.click(b, 0).unwrap();
            let events = heard(&said);
            let clicks = events.into_iter().filter(|(_, t)| *t == Touch::Press);
            pressed.extend(clicks.map(|(n, _)| n));
        }
        assert_eq!(pressed, [7, 8]);
    }
}

/// A numbered mark, occupies a moved button's old place.
#[test]
fn a_release_over_a_reference_does_not_press_a_button_that_moved() {
    let moved = State::new(false);
    let changed = moved.clone();
    let said = Said::default();
    let log = said.clone();
    let mut scene = Scene::new(move |_| {
        let mut views = Vec::new();
        if changed.get() {
            let text = Rich {
                text: "Order".into(),
                spans: [(0..5, Style::Mark(1))].into(),
            };
            let log = log.clone();
            let mark = Paragraph::rich(text)
                .label("Answer")
                .key(2)
                .on_mark(move |n, t| log.borrow_mut().push((n, t)));
            views.push(mark)
        }
        let log = log.clone();
        views.push(Button::new("Send", move || log.borrow_mut().push((0, Touch::Press))).key(1));
        Column::new(views)
    });
    show(&mut scene);
    let send = scene.id(1).unwrap();
    let place = scene.tree.bounds(send).unwrap();
    let at = (place.x + 6, place.y + 6);
    assert_eq!(scene.tree.hit(at.0, at.1), Some(send));
    receive(&mut scene, vec![button(1, at)]);
    moved.set(true);
    show(&mut scene);
    let text = scene.id(2).unwrap();
    assert_eq!(scene.tree.mark_at(text, at.0, at.1).unwrap().number, 1);
    receive(&mut scene, vec![button(0, at)]);
    let events = heard(&said);
    assert!(events.iter().all(|(_, t)| *t != Touch::Press), "{events:?}");
}
