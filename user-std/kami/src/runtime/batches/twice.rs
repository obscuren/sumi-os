//! Double clicks, with a picture after each event, between clicks or not until the end.
use super::*;

#[test]
fn a_double_click_opens_the_row_once() {
    for batch in [false, true] {
        let mut desk = Desk::new(Change::Nothing);
        let at = desk.at(seen::InTable::Row(2));
        let next = (at.0 + 4, at.1 + 4);
        let pair = [tap(at, 100), tap(next, 400_000_100)].concat();
        desk.send(&pair, batch);
        assert_eq!(desk.picks(), [2]);
        assert_eq!(*desk.log.borrow(), ["Opened 2"]);
        desk.send(&tap(next, 420_000_100), batch);
        assert_eq!(*desk.log.borrow(), ["Opened 2"]);
        desk.send(&[key(RETURN)], batch);
        assert_eq!(*desk.log.borrow(), ["Opened 2", "Opened 2"]);
    }
}

#[test]
fn two_slow_clicks_open_nothing() {
    for (time, by) in [(400_000_101, 0), (99, 0), (200, 5)] {
        let mut desk = Desk::new(Change::Nothing);
        let at = desk.at(seen::InTable::Row(2));
        desk.send(&[tap(at, 100), tap((at.0 + by, at.1), time)].concat(), true);
        assert_eq!(desk.picks(), [2]);
        assert!(desk.log.borrow().is_empty())
    }
}

#[test]
fn ctrl_and_two_clicks_open_nothing() {
    for modifier in [CTRL, SHIFT, mods::ALT, mods::SUPER] {
        for (one, two) in [(modifier, 0), (0, modifier), (modifier, modifier)] {
            let mut desk = Desk::new(Change::Nothing);
            let at = desk.at(seen::InTable::Row(2));
            let press = |time, mods| tap(at, time).map(|e| LocalInput { mods, ..e });
            desk.send(&[press(10, one), press(20, two)].concat(), true);
            assert!(desk.log.borrow().is_empty());
            if one == CTRL && two == CTRL {
                assert!(desk.picks().is_empty())
            }
        }
    }
}

#[test]
fn the_second_click_is_not_for_what_came_under_it() {
    use Change::*;
    use seen::InTable::{Column as Header, Row};
    for (change, target) in [
        (Remove, Row(1)),
        (Turn, Row(2)),
        (Replace, Row(2)),
        (Swap, Header(NAME)),
    ] {
        let mut desk = Desk::new(change);
        let at = desk.at(target);
        desk.send(&tap(at, 10), true);
        desk.send(&[ctrl(S)], true);
        let before = desk.say();
        desk.send(&tap(at, 20), true);
        assert_eq!(desk.say(), before, "{change:?}");
    }
    for (dialog, movement) in [(false, 0), (true, 0), (false, 5), (true, 5)] {
        let changed = State::new(false);
        let mut scene = Scene::new(move |_| {
            let change = changed.clone();
            let ask = Button::new("Ask", move || change.set(true)).key(1);
            let stop = Button::new("Stop", || panic!("a second click must not stop")).key(2);
            if !changed.get() {
                Column::new(ask)
            } else if dialog {
                Column::new(Dialog::new(stop))
            } else {
                Column::new((stop, ask))
            }
        });
        show(&mut scene);
        let at = button(&scene, "Ask");
        // Moving inside Ask does not cancel its action. Even if the release is
        // five pixels away, the next press at the original point is still guarded.
        let to = (at.0 + movement, at.1);
        assert_eq!(scene.tree.hit(to.0, to.1), scene.id(1));
        let [down, _] = tap(at, 10);
        let [_, up] = tap(to, 12);
        let mut events = vec![down];
        if movement != 0 {
            events.push(event(MOTION, 0, 0, to));
        }
        events.push(up);
        receive(&mut scene, events);
        show(&mut scene);
        assert_eq!(scene.tree.hit(at.0, at.1), scene.id(2));
        receive(&mut scene, tap(at, 20).to_vec());
    }
}

#[test]
fn the_same_button_takes_two_quick_clicks() {
    let count = State::new(0);
    let next = count.clone();
    let mut scene = Scene::new(move |_| {
        let next = next.clone();
        Button::new("Add", move || next.set(next.get() + 1))
    });
    show(&mut scene);
    let at = button(&scene, "Add");
    receive(&mut scene, [tap(at, 10), tap(at, 20)].concat());
    assert_eq!(count.get(), 2);
}

#[test]
fn two_buttons_far_apart_take_two_quick_clicks() {
    let log = Log::default();
    let writes = log.clone();
    let mut scene = Scene::new(move |_| {
        Row::new((
            Button::new("A", say(&writes, "A")),
            Button::new("B", say(&writes, "B")),
        ))
    });
    show(&mut scene);
    let [a, b] = ["A", "B"].map(|label| button(&scene, label));
    receive(&mut scene, [tap(a, 10), tap(b, 20)].concat());
    assert_eq!(*log.borrow(), ["A", "B"]);
}

#[test]
fn the_described_row_is_the_one_that_opens_among_several_selected() {
    use semantics::{Role, Surface, state::SELECTED};
    let mut desk = Desk::new(Change::Nothing);
    let surface = Surface {
        session: 1,
        generation: 1,
        window: 1,
    };
    desk.scene.invoke(Command::SelectAll).unwrap();
    show(&mut desk.scene);
    let before = desk.scene.describe(surface).unwrap();
    let row = before
        .nodes
        .iter()
        .find(|n| n.role == Role::Row && n.key == Some(3))
        .unwrap();
    assert_ne!(row.states & SELECTED, 0);
    assert_eq!(row.actions, 0);
    assert!(desk.log.borrow().is_empty());
    desk.scene.double_click(row, 0).unwrap();
    assert_eq!(*desk.log.borrow(), ["Opened 3"]);
    assert_eq!(desk.picks(), [3]);
    show(&mut desk.scene);
    let after = desk.scene.describe(surface).unwrap();
    let table = after.nodes.iter().find(|n| n.role == Role::Table).unwrap();
    assert!(table.focused && table.enabled);
    let selected = after.nodes.iter().filter(|n| n.states & SELECTED != 0);
    assert_eq!(selected.map(|n| n.key).collect::<Vec<_>>(), [Some(3)]);
    desk.scene.double_click(row, CTRL).unwrap();
    assert_eq!(*desk.log.borrow(), ["Opened 3"]);
}

#[test]
fn a_drag_or_a_lost_release_is_not_half_of_a_double_click() {
    for drag in [0, 1, 2] {
        let mut desk = Desk::new(Change::Nothing);
        let at = desk.at(seen::InTable::Row(2));
        let away = event(MOTION, 0, 0, (at.0 + 5, at.1));
        for n in 1..=2 {
            let [down, up] = tap(at, n);
            desk.send(&[down], true);
            if drag == n {
                desk.send(std::slice::from_ref(&away), true)
            }
            if drag != 0 || n == 2 {
                desk.send(&[up], true)
            }
        }
        assert!(desk.log.borrow().is_empty(), "{drag}")
    }
}

#[test]
fn the_second_press_of_the_other_button_does_not_run_the_menu() {
    for batch in [false, true] {
        let mut desk = Desk::new(Change::Nothing);
        let at = desk.at(seen::InTable::Row(3));
        let right = |time| tap(at, time).map(|e| LocalInput { code: 2, ..e });
        desk.send(&[right(10), right(20)].concat(), batch);
        assert!(desk.log.borrow().is_empty());
        assert_eq!(desk.picks(), [3]);
        assert!(desk.scene.popup.is_some());
        // The primary button is a fresh press on the first menu item.
        desk.send(&tap(at, 30), batch);
        assert_eq!(*desk.log.borrow(), ["Some(3)"])
    }
}

#[test]
fn a_rejected_release_cannot_supply_a_click_even_if_the_binding_returns() {
    for replace_sort in [false, true] {
        for replace_at in [0, 1, 2] {
            let other = State::new(false);
            let current = other.clone();
            let picked = [State::new(Picked::default()), State::new(Picked::default())];
            let sort = [State::new(None), State::new(None)];
            let orders = Rc::new(Orders(Version::new(), (1..=20).collect()));
            let opened = State::new(None);
            let record = opened.clone();
            let mut scene = Scene::new(move |_| {
                let switched = current.get();
                let record = record.clone();
                Table::new(
                    vec![TableColumn::new(NAME, "Name")],
                    orders.clone(),
                    picked[usize::from(switched && !replace_sort)].binding(),
                )
                .sorted(sort[usize::from(switched && replace_sort)].binding())
                .key(TABLE)
                .on_open(move |row| record.set(Some(row)))
            });
            show(&mut scene);
            let at = (100, 54);
            let id = scene.id(TABLE).unwrap();
            let row = scene.tree.row_at(id, at.0, at.1).unwrap();
            for click in 1..=2 {
                let [press, release] = tap(at, click * 10);
                receive(&mut scene, vec![press]);
                other.set(click == replace_at);
                show(&mut scene);
                assert_eq!(scene.id(TABLE), Some(id));
                receive(&mut scene, vec![release]);
                other.set(false);
                show(&mut scene);
            }
            assert_eq!(opened.get(), (replace_at == 0).then_some(row));
        }
    }
}

#[test]
fn the_same_row_still_opens_when_the_first_release_restores_its_selection() {
    for picture in [false, true] {
        let mut desk = Desk::new(Change::Nothing);
        let at = desk.at(seen::InTable::Row(2));
        desk.scene.invoke(Command::SelectAll).unwrap();
        show(&mut desk.scene);
        assert!(desk.picks().len() > 1);
        let [press, release] = tap(at, 10);
        desk.send(&[press], true);
        desk.picked.borrow().set(Picked::default());
        if picture {
            show(&mut desk.scene);
        }
        desk.send(&[release], true);
        assert_eq!(desk.picks(), [2]);
        desk.send(&tap(at, 20), true);
        assert_eq!(*desk.log.borrow(), ["Opened 2"]);
    }
}

#[test]
fn the_row_must_exist_at_each_release_even_if_it_returns() {
    for replace_at in [1, 2] {
        let mut desk = Desk::new(Change::Nothing);
        let at = desk.at(seen::InTable::Row(2));
        let rows = desk.orders.get();
        for click in 1..=2 {
            let [press, release] = tap(at, click * 10);
            desk.send(&[press], true);
            if click == replace_at {
                desk.orders
                    .update(|list| *list = Rc::new(Orders(Version::new(), (31..=50).collect())));
                show(&mut desk.scene);
            }
            desk.send(&[release], true);
            desk.orders.update(|list| *list = rows.clone());
            show(&mut desk.scene);
        }
        assert!(desk.log.borrow().is_empty());
    }
}

#[test]
fn a_release_across_the_row_boundary_cannot_open_on_either_click() {
    for outside in [1, 2] {
        let mut desk = Desk::new(Change::Nothing);
        let (x, y) = desk.at(seen::InTable::Row(2));
        let at = (x, y - 3);
        let previous = (x, y - 4);
        assert_eq!(
            desk.scene.look(previous.0, previous.1).spot,
            Some(seen::InTable::Row(1))
        );
        for n in 1..=2 {
            let [down, mut up] = tap(at, n);
            if n == outside {
                up.position = Some(previous);
            }
            desk.send(&[down, up], true);
        }
        assert!(desk.log.borrow().is_empty(), "release {outside}");
    }
}

#[test]
fn a_press_after_escape_begins_a_pair_on_the_row_it_reached() {
    // A picture can come between any two of the five events.
    for cuts in 0..16 {
        let mut desk = Desk::new(Change::Nothing);
        desk.send(&[key(DOWN)], true);
        assert!(desk.scene.keyboard_menu());
        show(&mut desk.scene);
        let at = desk.at(seen::InTable::Row(3));
        assert!(desk.scene.spot(at.0, at.1).is_none());
        let [a, b] = tap(at, 100_000_000);
        let [c, d] = tap(at, 200_000_000);
        let events = [key(keys::ESCAPE), a, b, c, d];
        let mut start = 0;
        for i in 0..events.len() {
            if cuts & (1 << i) != 0 || i + 1 == events.len() {
                desk.send(&events[start..=i], true);
                start = i + 1;
                if i == 2 {
                    assert_eq!(desk.picks(), [3]);
                    assert!(desk.log.borrow().is_empty());
                }
            }
        }
        assert_eq!(desk.picks(), [3]);
        assert_eq!(*desk.log.borrow(), ["Opened 3"], "cuts {cuts:04b}");
    }
}

#[test]
fn a_filtered_outside_press_cannot_dismiss_another_menu() {
    let mut desk = Desk::new(Change::Nothing);
    desk.send(&[key(DOWN)], true);
    assert!(desk.scene.keyboard_menu());
    show(&mut desk.scene);
    let at = desk.at(seen::InTable::Row(3));
    assert!(desk.scene.spot(at.0, at.1).is_none());
    desk.scene.paste_lost();
    show(&mut desk.scene);
    desk.scene.picture_sent();
    desk.scene.picture_ended(true, 12);
    let ready = 12 + sumi_window::hold::LOOK_NS;
    assert!(!desk.scene.under_strip(at));
    desk.send(&tap(at, ready - 10_000_000), true);
    assert!(desk.scene.popup.is_some());
    let commands = [keys::ESCAPE, DOWN, keys::MENU].map(|code| LocalInput {
        time_ns: ready + 10_000_000,
        ..key(code)
    });
    desk.send(&commands, true);
    assert_eq!(desk.picks(), [2]);
    assert!(desk.scene.popup.is_some());
    assert!(desk.scene.spot(at.0, at.1).is_none());
    desk.send(&tap(at, ready + 150_000_000), true);
    assert!(desk.scene.popup.is_some());
}

#[test]
fn a_press_that_arrived_before_a_menu_cannot_pair_with_its_edge() {
    let mut scene = Scene::new(|_| {
        let button = |label, id| {
            Button::new(label, || panic!("button"))
                .key(id)
                .grow(0)
                .context_menu(|m| m.command(Command::Open))
                .on_command(Command::Open, |_| true, |_| panic!("command"))
        };
        Column::new((
            button("A", 1),
            Button::new("Fixed", || panic!("fixed")).key(2).grow(0),
            button("B", 3),
        ))
    });
    show(&mut scene);
    scene.focus(scene.id(1).unwrap()).unwrap();
    show(&mut scene);
    assert!(scene.keyboard_menu());
    let r = scene.popup.as_ref().unwrap().geometry();
    scene.dismiss();
    show(&mut scene);
    let outside = (r.x + r.w as i32, r.y + 6);
    let inside = (outside.0 - 1, outside.1);
    for (x, y) in [inside, outside] {
        assert_eq!(scene.tree.hit(x, y), scene.id(2));
    }
    receive(
        &mut scene,
        [vec![key(keys::MENU)], tap(inside, 100_000_000).to_vec()].concat(),
    );
    show(&mut scene);
    assert!(scene.popup.is_some());
    receive(&mut scene, tap(outside, 200_000_000).to_vec());
    assert!(scene.popup.is_some());
    receive(&mut scene, tap(outside, 700_000_000).to_vec());
    assert!(scene.popup.is_none());
}

#[test]
fn dismissing_one_menu_does_not_dismiss_the_next_one() {
    let mut desk = Desk::new(Change::Nothing);
    let at = desk.at(seen::InTable::Row(3));
    for row in [1, 2] {
        desk.send(&[key(DOWN)], true);
        assert!(desk.scene.keyboard_menu());
        show(&mut desk.scene);
        assert_eq!(desk.picks(), [row]);
        assert!(desk.scene.spot(at.0, at.1).is_none());
        desk.send(&tap(at, row * 100_000_000), true);
        assert_eq!(desk.scene.popup.is_some(), row == 2);
        assert_eq!(desk.picks(), [row]);
    }
    desk.send(&tap(at, 700_000_000), true);
    assert!(desk.scene.popup.is_none());
    assert!(desk.log.borrow().is_empty());
}

#[test]
fn a_reopened_menu_at_the_same_place_cannot_take_the_second_press() {
    let mut desk = Desk::new(Change::Nothing);
    let open = |desk: &mut Desk| {
        desk.send(&[key(DOWN)], true);
        assert!(desk.scene.keyboard_menu());
        show(&mut desk.scene);
        let r = desk.scene.popup.as_ref().unwrap().geometry();
        (r.x + 5, r.y + 5)
    };
    let at = open(&mut desk);
    desk.send(&tap(at, 10), true);
    assert_eq!(*desk.log.borrow(), ["Some(1)"]);
    assert_eq!(open(&mut desk), at);
    desk.send(&tap(at, 100_000_010), true);
    assert_eq!(*desk.log.borrow(), ["Some(1)"]);
    assert!(desk.scene.popup.is_some());
    desk.send(&tap(at, 600_000_010), true);
    assert_eq!(*desk.log.borrow(), ["Some(1)", "Some(2)"]);
}

#[test]
fn a_selection_that_grows_between_clicks_still_opens_only_the_clicked_row() {
    let mut desk = Desk::new(Change::Nothing);
    let at = desk.at(seen::InTable::Row(2));
    desk.send(&tap(at, 10), true);
    desk.scene.invoke(Command::SelectAll).unwrap();
    show(&mut desk.scene);
    assert!(desk.picks().len() > 1);
    desk.send(&tap(at, 20), true);
    assert_eq!(desk.picks(), [2]);
    assert_eq!(*desk.log.borrow(), ["Opened 2"]);
}

#[test]
fn collapsing_a_selection_can_remove_the_row_before_it_opens() {
    let picked = State::new(Picked::default());
    let selection = picked.clone();
    let filter = State::new(false);
    let hide = filter.clone();
    let orders = Rc::new(Orders(Version::new(), vec![1, 2]));
    let filtered = Rc::new(Orders(Version::new(), vec![1]));
    let mut scene = Scene::new(move |_| {
        let rows = if hide.get() && selection.get().keys.len() == 1 {
            &filtered
        } else {
            &orders
        };
        Table::new(
            vec![TableColumn::new(NAME, "Name")],
            rows.clone(),
            selection.binding(),
        )
        .key(TABLE)
        .on_open(|_| panic!("the selected row has gone"))
    });
    show(&mut scene);
    let id = scene.id(TABLE).unwrap();
    let at = (
        20,
        (0..200)
            .find(|y| scene.tree.table_at(id, 20, *y) == Some(seen::InTable::Row(2)))
            .unwrap()
            + 3,
    );
    receive(&mut scene, tap(at, 10).to_vec());
    assert_eq!(picked.get().lead, Some(2));
    scene.invoke(Command::SelectAll).unwrap();
    filter.set(true);
    show(&mut scene);
    assert_eq!(picked.get().keys.len(), 2);
    receive(&mut scene, tap(at, 20).to_vec());
    show(&mut scene);
    assert!(!scene.tree.is_picked(id, 2));
}

#[test]
fn the_button_leaving_a_dialog_does_not_stay_pressed() {
    let picture = |press: bool| {
        let open = State::new(true);
        let active = open.clone();
        let mut scene = Scene::new(move |_| {
            let button =
                Button::new("Delete", || panic!("the button took the click")).key_in_window(1);
            if active.get() {
                Dialog::new(button).key(2)
            } else {
                button
            }
        });
        show(&mut scene);
        let id = scene.id(1).unwrap();
        let [down, up] = tap(at(&scene, 1), 10);
        if press {
            receive(&mut scene, vec![down]);
            show(&mut scene);
            assert!(scene.held.is_some());
        }
        open.set(false);
        show(&mut scene);
        assert_eq!(scene.focused(), Some(id));
        let paint = |scene: &mut Scene| {
            let mut pixels = vec![0; 300 * 200];
            let format = sumi_gfx::Format::Opaque;
            let mut canvas = Canvas::new(&mut pixels, 300, 200, 300, 1, format).unwrap();
            scene.paint(&mut canvas, true).unwrap();
            pixels
        };
        let closed = paint(&mut scene);
        if press {
            receive(&mut scene, vec![up]);
            show(&mut scene);
            assert!(paint(&mut scene) == closed);
        }
        closed
    };
    assert!(picture(true) == picture(false));
}

/// Even the same table, at the same place with the same rows, cannot
/// take a click from before its dialog opened or closed.
#[test]
fn a_table_press_cannot_cross_a_dialog() {
    for (before, after) in [(0, 0), (2, 2), (0, 2), (2, 0), (2, 3)] {
        for (picture, back) in [(false, false), (true, false), (true, true)] {
            for code in [1, 2] {
                let active = State::new(before);
                let dialog = active.clone();
                let opened = State::new(None);
                let record = opened.clone();
                let picked = State::new(Picked::default());
                let orders = Rc::new(Orders(Version::new(), (1..=20).collect()));
                let mut scene = Scene::new(move |_| {
                    let record = record.clone();
                    let table = Table::new(
                        vec![TableColumn::new(NAME, "Name")],
                        orders.clone(),
                        picked.binding(),
                    )
                    .key_in_window(TABLE)
                    .on_open(move |row| record.set(Some(row)))
                    .context_menu(|m| m.command(Command::Open));
                    match dialog.get() {
                        0 => table,
                        key => Dialog::new(table).key(key),
                    }
                });
                show(&mut scene);
                let id = scene.id(TABLE).unwrap();
                let at = (150, 90);
                let row = scene.tree.row_at(id, at.0, at.1).unwrap();
                receive(&mut scene, tap(at, 10).to_vec());
                show(&mut scene);
                let [press, release] = tap(at, 20).map(|e| LocalInput { code, ..e });
                receive(&mut scene, vec![press]);
                assert!(code != 1 || scene.held.as_ref().is_some_and(|p| p.open));
                show(&mut scene);
                active.set(after);
                if picture {
                    show(&mut scene);
                    if back {
                        active.set(before);
                        show(&mut scene);
                    }
                }
                receive(&mut scene, vec![release]);
                assert_eq!(scene.id(TABLE), Some(id));
                let stays = before == after;
                let case = (before, after, picture, back, code);
                assert_eq!(
                    opened.get(),
                    (stays && code == 1).then_some(row),
                    "{case:?}"
                );
                assert_eq!(scene.popup.is_some(), stays && code == 2, "{case:?}");
            }
        }
    }
}

#[test]
fn a_table_press_cannot_enter_the_dialog_that_selection_opens() {
    for on_press in [true, false] {
        let picked = State::new(Picked::default());
        let selection = picked.clone();
        let active = State::new(false);
        let allowed = active.clone();
        let orders = Rc::new(Orders(Version::new(), (1..=20).collect()));
        let mut scene = Scene::new(move |_| {
            let open = allowed.clone();
            let second = selection.get().lead.is_some();
            let table = Table::new(
                vec![TableColumn::new(NAME, "Name")],
                orders.clone(),
                selection.binding(),
            )
            .key_in_window(TABLE)
            .on_point(move |_, _| {
                if on_press && second {
                    open.set(true)
                }
            })
            .on_open(|_| panic!("the dialog took the click"));
            if allowed.get() && selection.get().keys.len() == 1 {
                Dialog::new(table).key(2)
            } else {
                table
            }
        });
        show(&mut scene);
        let at = (150, 90);
        receive(&mut scene, tap(at, 10).to_vec());
        show(&mut scene);
        assert!(scene.controls.dialog.is_none());
        if !on_press {
            scene.invoke(Command::SelectAll).unwrap();
            active.set(true);
            show(&mut scene);
            assert_eq!(picked.get().keys.len(), 20);
        }
        receive(&mut scene, tap(at, 20).to_vec());
        show(&mut scene);
        assert!(scene.controls.dialog.is_some());
    }
}

#[test]
fn the_second_header_press_cannot_sort_a_different_binding() {
    let second = State::new(false);
    let switch = second.clone();
    let first = State::new(None);
    let other = State::new(None);
    let bindings = [first.clone(), other.clone()];
    let picked = State::new(Picked::default());
    let orders = Rc::new(Orders(Version::new(), vec![1, 2]));
    let mut scene = Scene::new(move |_| {
        let column = TableColumn {
            sorts: true,
            ..TableColumn::new(NAME, "Name")
        };
        Table::new(vec![column], orders.clone(), picked.binding())
            .key(TABLE)
            .sorted(bindings[switch.get() as usize].binding())
    });
    show(&mut scene);
    let id = scene.id(TABLE).unwrap();
    let r = scene.tree.name_place(id, NAME).unwrap();
    let at = (r.x + 5, r.y + 5);
    receive(&mut scene, tap(at, 10).to_vec());
    assert_eq!(first.get().unwrap().column, NAME);
    second.set(true);
    show(&mut scene);
    receive(&mut scene, tap(at, 20).to_vec());
    assert!(other.get().is_none());
    receive(&mut scene, tap(at, 600_000_010).to_vec());
    assert_eq!(other.get().unwrap().column, NAME);
}

#[test]
fn a_menu_over_a_fixed_button_still_belongs_to_the_table_that_opened_it() {
    for replace in [false, true] {
        let picked = State::new(Picked::default());
        let other = State::new(Picked::default());
        let swapped = State::new(false);
        let current = swapped.clone();
        let orders = Rc::new(Orders(Version::new(), vec![1, 2]));
        let log = Log::default();
        let writes = log.clone();
        let mut scene = Scene::new(move |_| {
            let selection = if current.get() { &other } else { &picked };
            let writes = writes.clone();
            let table = Table::new(
                vec![TableColumn::new(NAME, "Name")],
                orders.clone(),
                selection.binding(),
            )
            .key(TABLE)
            .grow(1)
            .context_menu(|m| m.command(Command::Open))
            .on_command(
                Command::Open,
                |_| true,
                move |row| writes.borrow_mut().push(format!("{row:?}")),
            );
            Column::new((
                table,
                Button::new("Below", || panic!("button")).key(2).grow(0),
            ))
        });
        show(&mut scene);
        let id = scene.id(TABLE).unwrap();
        let open = |scene: &mut Scene| {
            assert_eq!(scene.id(TABLE), Some(id));
            scene.focus(id).unwrap();
            if scene.tree.picked_row(id).is_none() {
                receive(scene, vec![key(DOWN)]);
            }
            assert_eq!(scene.tree.picked_row(id), Some(1));
            assert!(scene.keyboard_menu());
            show(scene);
            let r = scene.popup.as_ref().unwrap().geometry();
            let at = (r.x + 8, r.y + 10);
            assert_eq!(scene.tree.hit(at.0, at.1), scene.id(2));
            at
        };
        let at = open(&mut scene);
        receive(&mut scene, tap(at, 10).to_vec());
        assert_eq!(*log.borrow(), ["Some(1)"]);
        swapped.set(replace);
        show(&mut scene);
        assert_eq!(open(&mut scene), at);
        receive(&mut scene, tap(at, 20).to_vec());
        if replace {
            assert_eq!(*log.borrow(), ["Some(1)"]);
            receive(&mut scene, tap(at, 600_000_010).to_vec());
        }
        assert_eq!(*log.borrow(), ["Some(1)", "Some(1)"]);
    }
}

#[test]
fn a_wheel_round_trip_before_the_second_press_keeps_the_same_row() {
    for picture in [false, true] {
        let mut desk = Desk::new(Change::Nothing);
        let at = desk.at(seen::InTable::Row(2));
        desk.send(&tap(at, 10), true);
        let mut events = [1, -1].map(|n| event(MOTION, SCROLL, n, at)).to_vec();
        if picture {
            desk.send(&events, true);
            events.clear();
            assert_eq!(desk.at(seen::InTable::Row(2)), at);
        }
        events.extend(tap(at, 20));
        desk.send(&events, true);
        assert_eq!(*desk.log.borrow(), ["Opened 2"], "picture={picture}");
    }
}

#[test]
fn a_second_press_can_drag_the_same_divider_beside_another_list_row() {
    let share = State::new(500);
    let width = share.clone();
    let selected = State::new(vec![]);
    let mut scene = Scene::new(move |_| {
        let rows = vec![(1, "One".into()), (2, "Two".into())];
        let list = FileTree::new(rows, selected.binding()).key(1);
        Split::at((Text::new("Left"), list), width.binding()).key(3)
    });
    show(&mut scene);
    let list = scene.id(1).unwrap();
    let divider = scene.id(3).unwrap();
    let at = (0..300)
        .flat_map(|x| (1..100).map(move |y| (x, y)))
        .find(|&(x, y)| {
            [y, y + 1].into_iter().all(|py| {
                scene.tree.bar_at(x, py) == Some(divider) && scene.tree.hit(x, py) == Some(list)
            }) && scene.tree.row_at(list, x, y) == Some(1)
                && scene.tree.row_at(list, x, y + 1) == Some(2)
        })
        .unwrap();
    receive(&mut scene, tap(at, 10).to_vec());
    show(&mut scene);
    let (x, y) = (at.0, at.1 + 1);
    let [press, _] = tap((x, y), 20);
    receive(&mut scene, vec![press, event(MOTION, 0, 0, (x + 20, y))]);
    assert!(share.get() > 500);
}

#[test]
fn grabbing_a_divider_beside_a_field_does_not_leave_a_password() {
    let active = State::new(true);
    let password = active.clone();
    let share = State::new(500);
    let words = State::new(String::new());
    let mut scene = Scene::new(move |_| {
        let left = if password.get() {
            Password::new(1, "Password").autofocus(true)
        } else {
            Text::new("Left")
        };
        let right = TextEditor::new(words.binding()).key(2);
        Split::at((left, right), share.binding()).key(3)
    });
    show(&mut scene);
    assert_eq!(scene.focused(), scene.id(1));
    active.set(false);
    show(&mut scene);
    assert!(scene.is_astray());
    let before = scene.focused();
    let x = (0..300)
        .find(|&x| scene.tree.bar_at(x, 50) == scene.id(3) && scene.tree.hit(x, 50) == scene.id(2))
        .unwrap();
    receive(&mut scene, tap((x, 50), 10).to_vec());
    assert_eq!(scene.focused(), before);
    assert!(scene.is_astray());
}

#[test]
fn a_secondary_press_beside_a_divider_belongs_to_its_child() {
    let replaced = State::new(false);
    let changed = replaced.clone();
    let share = State::new(500);
    let count = State::new(0);
    let clicks = count.clone();
    let mut scene = Scene::new(move |_| {
        let clicks = clicks.clone();
        let left = if changed.get() {
            Drawing::new("After", |_, _| {})
                .key(2)
                .context_menu(|m| m.command(Command::Open))
                .on_context_point(move |_, _| clicks.set(clicks.get() + 1))
        } else {
            Drawing::new("Before", |_, _| {}).key(1)
        };
        Split::at((left, Text::new("Right")), share.binding()).key(3)
    });
    show(&mut scene);
    let bar = scene.id(3).unwrap();
    let x = (0..300)
        .find(|&x| scene.tree.bar_at(x, 50) == Some(bar) && scene.tree.hit(x, 50) == scene.id(1))
        .unwrap();
    let right = |time| {
        tap((x, 50), time)
            .map(|e| LocalInput { code: 2, ..e })
            .to_vec()
    };
    receive(&mut scene, right(10));
    assert!(scene.popup.is_none());
    replaced.set(true);
    show(&mut scene);
    assert_eq!(scene.tree.bar_at(x, 50), Some(bar));
    assert_eq!(scene.tree.hit(x, 50), scene.id(2));
    receive(&mut scene, right(20));
    assert_eq!(count.get(), 0);
    assert!(scene.popup.is_none());
    receive(&mut scene, right(600_000_010));
    assert_eq!(count.get(), 1);
    assert!(scene.popup.is_some());
}

#[test]
fn the_second_press_needs_the_original_row_or_column_before_focus_and_point() {
    for header in [false, true] {
        for split in [false, true] {
            let removed = State::new(false);
            let points = Rc::new(std::cell::Cell::new(0));
            let hits = points.clone();
            let picked = State::new(Picked::default());
            let before = Rc::new(Orders(Version::new(), vec![1, 2]));
            let after = Rc::new(Orders(Version::new(), vec![2]));
            let mut scene = Scene::new(move |_| {
                let mut columns = vec![TableColumn::new(TOTAL, "Total")];
                if !header || !removed.get() {
                    columns.insert(
                        0,
                        TableColumn {
                            sorts: true,
                            ..TableColumn::new(NAME, "Name")
                        },
                    );
                }
                let rows = if removed.get() {
                    after.clone()
                } else {
                    before.clone()
                };
                let (hits, remove) = (hits.clone(), removed.clone());
                let table = Table::new(columns, rows, picked.binding())
                    .key(TABLE)
                    .on_point(move |_, _| hits.set(hits.get() + 1))
                    .on_command(Command::Save, |_| true, move |_| remove.set(true));
                Column::new((table, Button::new("Other", || {}).key(2)))
            });
            show(&mut scene);
            let id = scene.id(TABLE).unwrap();
            let target = if header {
                seen::InTable::Column(NAME)
            } else {
                seen::InTable::Row(1)
            };
            let at = (1..180)
                .map(|y| (5, y))
                .find(|&(x, y)| scene.tree.table_at(id, x, y) == Some(target))
                .unwrap();
            let mut events = tap(at, 10).to_vec();
            events.extend([ctrl(S), key(TAB)]);
            if split {
                receive(&mut scene, std::mem::take(&mut events));
                show(&mut scene);
            }
            events.extend(tap(at, 20));
            let look = scene.look_at(&events);
            let last = scene.dispatch_seen(events, vec![], look).unwrap();
            assert_eq!(points.get(), 1, "header={header}, split={split}");
            assert_eq!(scene.focused(), scene.id(2));
            assert!(last.left_out);
        }
    }
}

#[test]
fn two_presses_with_one_picture_still_need_the_list_row() {
    let rows = State::new(vec![1, 2]);
    let picked = State::new(vec![]);
    let mut scene = Scene::new(move |_| {
        let shown = rows.get().into_iter().map(|n| (n, format!("Order {n}")));
        let rows = rows.clone();
        FileTree::new(shown.collect(), picked.binding())
            .key(1)
            .on_command(Command::Save, |_| true, move |_| rows.set(vec![2]))
    });
    show(&mut scene);
    let at = at(&scene, 1);
    let mut events = tap(at, 10).to_vec();
    events.push(ctrl(S));
    events.extend(tap(at, 20));
    let look = scene.look_at(&events);
    assert!(scene.dispatch_seen(events, vec![], look).unwrap().left_out);
}

#[test]
fn two_presses_with_one_picture_can_still_open_a_row_that_moved() {
    let mut desk = Desk::new(Change::Insert);
    let at = desk.at(seen::InTable::Row(2));
    let mut events = tap(at, 10).to_vec();
    events.push(ctrl(S));
    events.extend(tap(at, 20));
    desk.send(&events, true);
    assert_eq!(*desk.log.borrow(), ["Opened 2"]);
}

#[test]
fn a_row_must_be_there_at_the_end_of_the_second_click() {
    let mut desk = Desk::new(Change::Remove);
    let at = desk.at(seen::InTable::Row(1));
    let [press, release] = tap(at, 20);
    desk.send(&tap(at, 10), true);
    desk.send(&[press, ctrl(S)], true);
    desk.send(&[release], true);
    assert!(desk.picks().is_empty());
    assert!(desk.log.borrow().is_empty())
}

#[test]
fn a_list_click_can_end_at_its_old_place_but_the_next_is_not_for_its_replacement() {
    let picked = State::new(vec![]);
    let rows = State::new(vec![1, 2, 3]);
    let (all, selection) = (rows.clone(), picked.clone());
    let mut scene = Scene::new(move |_| {
        let rows = all.get().into_iter().map(|n| (n, format!("Order {n}")));
        FileTree::new(rows.collect(), selection.binding()).key(1)
    });
    show(&mut scene);
    let at = at(&scene, 1);
    let [press, release] = tap(at, 10);
    receive(&mut scene, vec![press]);
    rows.set(vec![2, 1, 3]);
    show(&mut scene);
    receive(&mut scene, vec![release]);
    assert_eq!(picked.get(), [1]);
    show(&mut scene);
    receive(&mut scene, tap(at, 20).to_vec());
    assert_eq!(picked.get(), [1]);
    receive(&mut scene, tap(at, 1_000_000_000).to_vec());
    assert_eq!(picked.get(), [2])
}

#[test]
fn the_next_document_can_reuse_a_row_key_without_taking_a_second_press() {
    let mut desk = Desk::new(Change::Nothing);
    let at = desk.at(seen::InTable::Row(2));
    desk.send(&tap(at, 10), true);
    desk.scene.change_document();
    desk.picked.borrow().set(Picked::default());
    show(&mut desk.scene);
    desk.send(&tap(at, 20), true);
    assert!(desk.picks().is_empty());
    assert!(desk.log.borrow().is_empty());
}

#[test]
fn a_press_queued_before_a_dialog_guards_what_it_would_have_pressed() {
    let active = State::new(true);
    let dialog = active.clone();
    let n = State::new(0);
    let sent = n.clone();
    let mut scene = Scene::new(move |_| {
        let sent = sent.clone();
        if dialog.get() {
            Column::new(Dialog::new(Button::new("Send", move || {
                sent.set(sent.get() + 1)
            })))
        } else {
            Column::new(Text::new("Notes"))
        }
    });
    show(&mut scene);
    let at = button(&scene, "Send");
    active.set(false);
    show(&mut scene);
    let taps = tap(at, 10).to_vec();
    let mut queued = scene.look_at(&taps);
    queued.last = Some(scene.controls.views.keys().copied().max().unwrap());
    active.set(true);
    show(&mut scene);
    assert!(scene.dispatch_seen(taps, vec![], queued).unwrap().left_out);
    assert_eq!(n.get(), 0);
    receive(&mut scene, tap(at, 20).to_vec());
    assert_eq!(n.get(), 0);
    receive(&mut scene, tap(at, 600_000_010).to_vec());
    assert_eq!(n.get(), 1);
}

#[test]
fn a_press_left_out_after_a_lost_paste_guards_against_a_replacement() {
    let mut desk = Desk::new(Change::Replace);
    let at = desk.at(seen::InTable::Row(2));
    desk.scene.lost = Some(sumi_window::strip::Seen::Shown(10));
    let now = 10 + sumi_window::hold::LOOK_NS;
    desk.send(&tap(at, now - 1), true);
    desk.scene.invoke(Command::Save).unwrap();
    show(&mut desk.scene);
    desk.send(&tap(at, now), true);
    assert!(desk.picks().is_empty());
    desk.send(&tap(at, now + 600_000_000), true);
    assert_eq!(desk.picks(), [2]);
    assert!(desk.log.borrow().is_empty())
}

#[test]
fn a_press_left_out_after_a_lost_paste_cannot_begin_an_open() {
    let mut desk = Desk::new(Change::Nothing);
    let at = desk.at(seen::InTable::Row(2));
    desk.scene.lost = Some(sumi_window::strip::Seen::Shown(10));
    let now = 10 + sumi_window::hold::LOOK_NS;
    desk.send(&tap(at, now - 1), true);
    assert!(desk.picks().is_empty());
    desk.send(&tap(at, now), true);
    assert_eq!(desk.picks(), [2]);
    assert!(desk.log.borrow().is_empty())
}

#[test]
fn a_refused_second_press_does_not_lend_its_proof_to_a_drawing() {
    let changed = State::new(false);
    let mut scene = Scene::new(move |_| {
        let next = changed.clone();
        if changed.get() {
            Drawing::new("Preview", |_, _| {}).on_point(|_, _| panic!("another control"))
        } else {
            Button::new("Preview", move || next.set(true))
        }
    });
    show(&mut scene);
    let at = button(&scene, "Preview");
    receive(&mut scene, tap(at, 10).to_vec());
    show(&mut scene);
    let events = tap(at, 20).to_vec();
    let seen = scene.look_at(&events);
    assert!(scene.dispatch_seen(events, vec![], seen).unwrap().left_out)
}
