//! A single command on the table and the field beside it. The field keeps its editing keys, even
//! with the same command available there.
use super::*;
use crate::keys::{ALT, BACKSPACE, CTRL, DELETE, F2, R, SHIFT, SUPER, UP, Z};

const TABLE: Id = 7;
const FIELD: Id = 8;

#[test]
fn navigation_keys_need_a_scroll_target_to_take_priority() {
    use crate::keys::{PAGE_DOWN, PAGE_UP};
    for keys in [
        [(PAGE_DOWN, 0), (PAGE_UP, SHIFT), (DOWN, 0), (UP, SHIFT)],
        [(HOME, 0), (END, 0), (HOME, SHIFT), (END, SHIFT)],
    ] {
        for in_scroll in [false, true] {
            let calls = Rc::new(Cell::new(0));
            let count = calls.clone();
            let mut scene = Scene::new(move |_| {
                let count = count.clone();
                let button = Button::new("More", || {}).key(7).on_command(
                    Command::Print,
                    |_| true,
                    move |_| count.set(count.get() + 1),
                );
                if in_scroll {
                    Scroll::new(Column::new((button, Paragraph::new("Line\n".repeat(90)))))
                } else {
                    button
                }
            });
            bind(&mut scene, &keys);
            scene.update(300, 160, 1).unwrap();
            scene.focus(scene.id(7).unwrap()).unwrap();
            // The Up keys are already at the top. They still belong to the area.
            for &(key, mods) in keys.iter().rev() {
                scene.key(key, mods, false);
            }
            assert_eq!(calls.get(), if in_scroll { 0 } else { 4 });
        }
    }
}

fn bind(scene: &mut Scene, keys: &[(u16, u16)]) {
    let mut spec = Spec::new(Command::Print, "Print", Schema::None).unwrap();
    for &(key, modifiers) in keys {
        spec = spec.shortcut(Shortcut { key, modifiers });
    }
    scene.register(spec).unwrap()
}

fn orders(keys: &[(u16, u16)]) -> (Rig, State<String>, Rc<Cell<u32>>) {
    let text = State::new(String::new());
    let picked = State::new(Picked::default());
    let count = Rc::new(Cell::new(0));
    let (name, calls) = (text.clone(), count.clone());
    let mut r = Rig::with(move |_| {
        let rows = Rc::new(Mails(table::Version::new(), vec![1, 2]));
        let list = Table::new(vec![TableColumn::new(1, "Order")], rows, picked.binding())
            .key(TABLE)
            .context_menu(|m| {
                m.command(Command::Print)
                    .submenu("Review", |m| m.command(Command::Print))
            });
        let field = TextEditor::new(name.binding()).key(FIELD);
        let calls = calls.clone();
        Some(Column::new((list, field)).on_command(
            Command::Print,
            |_| true,
            move |_| calls.set(calls.get() + 1),
        ))
    });
    bind(&mut r.scene, keys);
    r.scene.focus(r.scene.id(TABLE).unwrap()).unwrap();
    (r, text, count)
}

#[test]
fn delete_in_a_field_is_not_the_command() {
    for mods in [0, SHIFT] {
        let (mut r, text, count) = orders(&[(DELETE, mods)]);
        r.key(DELETE, mods);
        assert_eq!(count.get(), 1);
        r.scene.focus(r.scene.id(FIELD).unwrap()).unwrap();
        r.letters("ab");
        r.key(HOME, 0);
        r.key(DELETE, mods);
        assert_eq!(text.get(), "b");
        r.key(END, 0);
        r.key(DELETE, mods);
        assert_eq!(count.get(), 1, "even at the end of the field");
    }
}

#[test]
fn backspace_goes_up_only_when_the_table_has_the_keys() {
    let (mut r, text, count) = orders(&[(BACKSPACE, 0)]);
    r.scene.focus(r.scene.id(FIELD).unwrap()).unwrap();
    r.letters("ab");
    r.input(vec![held(BACKSPACE, 0, 1), held(BACKSPACE, 0, 2)]);
    assert_eq!((text.get().as_str(), count.get()), ("", 0));
    r.key(BACKSPACE, 0);
    assert_eq!(count.get(), 0);
    r.scene.focus(r.scene.id(TABLE).unwrap()).unwrap();
    r.key(BACKSPACE, 0);
    assert_eq!(count.get(), 1);
}

#[test]
fn a_command_answers_to_each_of_its_keys() {
    let keys = [(UP, ALT), (R, CTRL), (F2, 0), (R, SHIFT)];
    let (mut r, _, count) = orders(&keys);
    for (i, (code, mods)) in keys.into_iter().enumerate() {
        r.key(code, mods);
        assert_eq!(count.get(), i as u32 + 1);
    }
    r.key(UP, ALT | SHIFT);
    r.key(R, 0);
    r.key(F2, CTRL);
    assert_eq!(count.get(), 4);
}

#[test]
fn only_keys_the_table_does_not_use_are_shortcuts() {
    let (mut r, _, count) = orders(&[(UP, 0), (DOWN, SHIFT), (RETURN, 0), (SPACE, 0)]);
    r.key(UP, 0);
    r.key(DOWN, SHIFT);
    assert_eq!(count.get(), 0);
    // This table has no on_open handler or button to press.
    r.key(RETURN, 0);
    r.key(SPACE, 0);
    assert_eq!(count.get(), 2);
}

#[test]
fn a_held_key_runs_a_command_once() {
    for (code, mods) in [(DELETE, SHIFT), (BACKSPACE, 0), (R, 0), (R, CTRL)] {
        let (mut r, text, count) = orders(&[(code, mods)]);
        r.input(vec![held(code, mods, 1), held(code, mods, 2)]);
        assert_eq!(count.get(), 1);
        r.scene.focus(r.scene.id(FIELD).unwrap()).unwrap();
        r.letters("a");
        if code == DELETE {
            r.key(HOME, 0);
        }
        // The modifier was released first. The next repeat even has a text of its own for R.
        r.input(vec![held(code, 0, 2)]);
        assert_eq!((text.get().as_str(), count.get()), ("a", 1));
        r.scene.focus(r.scene.id(TABLE).unwrap()).unwrap();
        r.key(code, mods);
        assert_eq!(count.get(), 2);
    }
}

#[test]
fn letters_and_undo_belong_to_the_field() {
    let (mut r, text, count) = orders(&[(R, 0), (R, SHIFT)]);
    r.scene.focus(r.scene.id(FIELD).unwrap()).unwrap();
    // No paired text in an application's own tests.
    r.scene.key(R, 0, false);
    r.scene.key(R, SHIFT, false);
    r.letters("rR");
    assert_eq!(text.get(), "rR");
    r.key(Z, SUPER);
    assert_eq!(text.get(), "r");
    r.key(Z, CTRL);
    assert_eq!((text.get().as_str(), count.get()), ("", 0));
}

#[test]
fn a_held_shortcut_neither_searches_a_menu_nor_types_in_a_dialog() {
    let (mut r, _, count) = orders(&[(R, 0), (F2, 0)]);
    r.input(vec![held(R, 0, 1), held(MENU, 0, 1), held(R, 0, 2)]);
    assert!(r.scene.menu_rows()[0].focused);
    r.key(F2, 0);
    r.key(ESCAPE, 0);
    r.dialog.set(true);
    r.turns();
    r.input(vec![held(R, 0, 2), held(F2, 0, 1)]);
    assert_eq!(r.texts[1].get(), "");
    assert_eq!(count.get(), 1);
    r.input(vec![held(R, 0, 1), held(R, 0, 2)]);
    assert_eq!(r.texts[1].get(), "rr");
}

#[test]
fn a_shortcut_waits_for_a_paste_and_does_nothing_if_it_was_lost() {
    for (answer, runs) in [(Say::Yes, 1), (Say::No, 0)] {
        let (mut r, text, count) = orders(&[(F2, 0)]);
        r.scene.focus(r.scene.id(FIELD).unwrap()).unwrap();
        r.desktop(PASTE);
        r.key(F2, 0);
        assert_eq!(count.get(), 0);
        r.say(answer);
        assert_eq!(text.get(), if runs != 0 { "sumi" } else { "" });
        assert_eq!(count.get(), runs);
    }
}

#[test]
fn after_a_lost_paste_delete_reaches_the_editor_but_never_a_command() {
    let calls = Log::default();
    let log = calls.clone();
    let mut r = Rig::with(move |_| {
        let (keys, commands) = (log.clone(), log.clone());
        let editor = Drawing::new("Editor", |_, _| {})
            .on_text(|_| {})
            .on_key(move |code, _, _| {
                if code == DELETE {
                    keys.borrow_mut().push("key".into());
                }
                false
            })
            .on_command(
                Command::Print,
                |_| true,
                move |_| commands.borrow_mut().push("command".into()),
            );
        Some(editor.key(7))
    });
    bind(&mut r.scene, &[(DELETE, 0)]);
    r.scene.focus(r.scene.id(7).unwrap()).unwrap();
    r.key(DELETE, 0);
    assert_eq!(calls.take(), ["key", "command"]);
    r.desktop(PASTE);
    r.key(DELETE, 0);
    r.say(Say::No);
    assert_eq!(calls.take(), ["key"]);
}
