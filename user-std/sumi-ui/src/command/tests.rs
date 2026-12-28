use super::*;
use Command::*;
use Target::*;
use sumi_proto::screen::mods::{ALT, CTRL, SHIFT, SUPER};
#[derive(Default)]
struct Editor {
    state: std::collections::BTreeMap<Target, State>,
    ran: Vec<Target>,
}
impl Handler for Editor {
    fn validate(&self, t: Target, _: &Command, _: &Argument) -> State {
        self.state.get(&t).copied().unwrap_or(State::Unsupported)
    }
    fn perform(&mut self, t: Target, _: &Command, _: &Argument) -> Outcome {
        self.ran.push(t);
        Outcome::Deferred
    }
}
fn tree() -> Tree {
    let mut t = Tree::new(1, Kind::Column).unwrap();
    t.add(1, Node::new(2, Kind::Field)).unwrap();
    t.add(1, Node::new(3, Kind::Dialog)).unwrap();
    t.add(3, Node::new(4, Kind::Button)).unwrap();
    t.focus(2).unwrap();
    t
}
fn ctx(t: &Tree) -> Context<'_> {
    Context {
        key: Some(Window {
            tree: t,
            id: 7,
            document: Some(9),
            associated: Some(Main {
                id: 8,
                document: Some(10),
            }),
        }),
    }
}
fn spec() -> Spec {
    Spec::new(Save, "Save", Schema::None).unwrap().with_main()
}
#[test]
fn chain_and_execution_stop_at_first_handler() {
    let mut t = tree();
    let mut h = Editor::default();
    let spec = spec();
    let validate = |t: &Tree, h: &Editor| ctx(t).resolve(&spec, Origin::Focus, Argument::None, h);
    assert_eq!(
        ctx(&t).chain(&spec, Origin::Focus).unwrap(),
        [
            Widget(7, 2),
            Widget(7, 1),
            Document(9),
            Delegate(7),
            Document(10),
            Delegate(8),
            Application,
            Framework
        ]
    );
    h.state.insert(Application, State::Enabled);
    h.state.insert(Document(10), State::Enabled);
    h.state.insert(Widget(7, 2), State::Disabled);
    assert_eq!(validate(&t, &h).err(), Some(Reject::Disabled));
    h.state.clear();
    assert_eq!(validate(&t, &h).err(), Some(Reject::Unsupported));
    h.state.insert(Document(10), State::Enabled);
    h.state.insert(Application, State::Enabled);
    let a = validate(&t, &h).unwrap();
    t.focus(4).unwrap();
    assert_eq!(a.execute(&ctx(&t), &mut h), Err(Reject::Stale));
    let a = validate(&t, &h).unwrap();
    assert_eq!(a.execute(&ctx(&t), &mut h), Ok(Outcome::Deferred));
    assert_eq!(h.ran, [Document(10)]);
    let a = validate(&t, &h).unwrap();
    h.state.remove(&Document(10));
    assert_eq!(a.execute(&ctx(&t), &mut h), Err(Reject::Stale));
    assert_eq!(h.ran.len(), 1)
}
#[test]
fn modal_context_and_bound_actions_cannot_escape() {
    let mut t = tree();
    let mut h = Editor::default();
    let s = spec();
    h.state.insert(Application, State::Enabled);
    h.state.insert(Widget(7, 4), State::Enabled);
    let a = ctx(&t)
        .resolve(&s, Origin::Context(4), Argument::None, &h)
        .unwrap();
    t.focus(4).unwrap();
    assert_eq!(a.execute(&ctx(&t), &mut h), Ok(Outcome::Deferred));
    assert_eq!(
        ctx(&t)
            .resolve(&s, Origin::Bound(Document(9)), Argument::None, &h)
            .err(),
        Some(Reject::Unsupported)
    );
    let a = ctx(&t)
        .resolve(&s, Origin::Bound(Widget(7, 4)), Argument::None, &h)
        .unwrap();
    t.remove(4).unwrap();
    assert!(a.execute(&ctx(&t), &mut h).is_err());
    t.modal(Some(3)).unwrap();
    assert_eq!(ctx(&t).chain(&s, Origin::Focus).unwrap(), [Widget(7, 3)]);
    assert!(ctx(&t).chain(&s, Origin::Context(2)).is_err());
    assert!(ctx(&t).chain(&s, Origin::Bound(Application)).is_err());
}
#[test]
fn associated_window_cycles_and_shared_documents() {
    let t = tree();
    let mut c = ctx(&t);
    c.key.as_mut().unwrap().associated = Some(Main {
        id: 7,
        document: None,
    });
    assert!(c.chain(&spec(), Origin::Focus).is_err());
    c.key.as_mut().unwrap().associated = Some(Main {
        id: 8,
        document: Some(9),
    });
    assert_eq!(
        c.chain(&spec(), Origin::Focus)
            .unwrap()
            .iter()
            .filter(|x| **x == Document(9))
            .count(),
        1
    );
}
#[test]
fn shortcuts_and_argument_schema_are_local() {
    let t = tree();
    let mut table = Commands::default();
    let k = Shortcut {
        modifiers: 1,
        key: 31,
    };
    table.add(spec().shortcut(k)).unwrap();
    assert!(
        table
            .add(Spec::new(Copy, "Copy", Schema::None).unwrap().shortcut(k))
            .is_err()
    );
    assert!(Spec::new(Custom("notNamespaced".into()), "Foo", Schema::Text).is_err());
    let s = table.lookup(k).unwrap();
    assert_eq!(s.command(), &Save);
    assert_eq!(
        ctx(&t)
            .resolve(
                s,
                Origin::Focus,
                Argument::Text("arg".into()),
                &Editor::default()
            )
            .err(),
        Some(Reject::Invalid)
    );
}
fn key(modifiers: u16, key: u16) -> Shortcut {
    Shortcut { modifiers, key }
}
#[test]
fn a_command_answers_to_each_of_its_keys() {
    let mut commands = Commands::default();
    let keys = [
        key(SUPER, 0x1d),
        key(CTRL, 0x1d),
        key(0, 0x3b),
        key(SHIFT, 0x4c),
    ];
    let undo = Spec::new(Undo, "Undo", Schema::None).unwrap();
    assert!(undo.bindings().is_empty());
    commands
        .add(keys.into_iter().fold(undo, Spec::shortcut))
        .unwrap();
    assert_eq!(commands.get(&Undo).unwrap().bindings(), keys);
    for k in keys {
        assert_eq!(commands.lookup(k).map(Spec::command), Some(&Undo));
    }
    for other in [key(SUPER | SHIFT, 0x1d), key(0, 0x1d), key(0, 0x4c)] {
        assert!(commands.lookup(other).is_none());
    }
}
#[test]
fn shortcut_text_names_the_physical_key_and_each_modifier() {
    for (k, name) in [
        (key(SUPER, 0x1d), "Super+Z"),
        (key(CTRL, 0x1d), "Ctrl+Z"),
        (key(CTRL | SHIFT, 0x16), "Ctrl+Shift+S"),
        (key(SUPER | SHIFT, 0x1d), "Super+Shift+Z"),
        (key(CTRL | ALT | SUPER | SHIFT, 4), "Ctrl+Alt+Super+Shift+A"),
        (key(0, 0x1e), "1"),
        (key(0, 0x27), "0"),
        (key(0, 0x28), "Return"),
        (key(0, 0x29), "Escape"),
        (key(0, 0x2a), "Backspace"),
        (key(0, 0x2b), "Tab"),
        (key(0, 0x2c), "Space"),
        (key(CTRL, 0x36), "Ctrl+,"),
        (key(0, 0x49), "Insert"),
        (key(0, 0x4a), "Home"),
        (key(0, 0x4b), "Page Up"),
        (key(0, 0x4c), "Delete"),
        (key(SHIFT, 0x4c), "Shift+Delete"),
        (key(0, 0x4d), "End"),
        (key(0, 0x4e), "Page Down"),
        (key(ALT, 0x4f), "Alt+Right"),
        (key(ALT, 0x50), "Alt+Left"),
        (key(ALT, 0x51), "Alt+Down"),
        (key(ALT, 0x52), "Alt+Up"),
        (key(0, 0x58), "Keypad Enter"),
        (key(0, 0x65), "Menu"),
    ] {
        assert_eq!(k.text(), name);
    }
    for number in 1..=12 {
        let k = key(0, 0x39 + number);
        assert_eq!(k.text(), format!("F{number}"));
        Commands::default().add(spec().shortcut(k)).unwrap();
    }
}
#[test]
fn two_commands_cannot_share_a_key() {
    let mut commands = Commands::default();
    let save = key(CTRL, 0x16);
    let other = key(CTRL | SHIFT, 0x16);
    commands.add(spec().shortcut(save)).unwrap();
    let save_as = Spec::new(SaveAs, "Save As", Schema::None).unwrap();
    for keys in [[save, other], [other, save]] {
        let clash = keys.into_iter().fold(save_as.clone(), Spec::shortcut);
        assert_eq!(commands.add(clash), Err(Reject::Invalid));
        assert_eq!(commands.lookup(save).unwrap().command(), &Save);
        assert!(commands.get(&SaveAs).is_none());
    }
    // Neither failed registration claimed the free key.
    commands.add(save_as.shortcut(other)).unwrap();
}
#[test]
fn a_fifth_key_or_a_duplicate_refuses_the_whole_command() {
    let mut commands = Commands::default();
    let keys = [key(ALT, 0x52), key(0, 0x2a), key(0, 0x3b), key(SHIFT, 0x4c)];
    let four = keys.into_iter().fold(spec(), Spec::shortcut);
    let fifth = key(0, 0x4c);
    for bad in [
        four.clone().shortcut(fifth),
        spec().shortcut(keys[0]).shortcut(keys[1]).shortcut(keys[0]),
    ] {
        assert_eq!(commands.add(bad), Err(Reject::Invalid));
        assert_eq!(commands.iter().count(), 0);
    }
    commands.add(four).unwrap();
    assert!(commands.lookup(fifth).is_none());
}
#[test]
fn an_unknown_key_or_modifier_refuses_the_whole_command() {
    let first = key(ALT, 0x52);
    for bad in [
        key(0, 0),
        key(CTRL, 3),
        key(0, 0x32),
        key(0, 0xe0),
        key(0, 0xe7),
        key(0, 0xff),
        key(0, u16::MAX),
        key(16, 0x3b),
        key(0x8000 | CTRL, 0x1d),
    ] {
        let mut commands = Commands::default();
        let invalid = spec().shortcut(first).shortcut(bad);
        assert_eq!(commands.add(invalid), Err(Reject::Invalid), "{bad:?}");
        commands.add(spec().shortcut(first)).unwrap();
    }
}
#[test]
fn a_key_of_the_desktop_is_refused() {
    let mut commands = Commands::default();
    let first = key(ALT, 0x52);
    let reserved: &[(u16, &[u16])] = &[
        (SUPER, &[0x10, 0x1e, 0x1f, 0x20, 0x21, 0x28, 0x29, 0x2b, 0x2c]),
        (SUPER, &[0x4f, 0x50, 0x51, 0x52]),
        (SUPER | SHIFT, &[0x09, 0x1e, 0x1f, 0x20, 0x21, 0x4f, 0x50]),
        (CTRL | ALT, &[0x0a, 0x0f, 0x14, 0x29, 0x2a]),
        (CTRL | ALT | SHIFT, &[0x29, 0x2a]),
    ];
    for &(modifiers, codes) in reserved {
        for &code in codes {
            let k = key(modifiers, code);
            let bad = spec().shortcut(first).shortcut(k);
            assert_eq!(commands.add(bad), Err(Reject::Invalid), "{k:?}");
        }
    }
    for modifiers in [SUPER, SUPER | CTRL, CTRL | ALT, CTRL | ALT | SHIFT] {
        for code in (0x3a..=0x3f).chain([0x45]) {
            let k = key(modifiers, code);
            assert_eq!(commands.add(spec().shortcut(k)), Err(Reject::Invalid), "{k:?}");
        }
    }
    // A close neighbour can be the app's. The gallery editor uses Super+O and Super+S.
    for k in [
        key(SUPER, 0x09),
        key(SUPER, 0x12),
        key(SUPER, 0x16),
        key(SUPER, 0x22),
        key(SUPER | SHIFT, 0x52),
        key(SUPER | CTRL, 0x50),
        key(ALT, 0x3b),
        key(SUPER, 0x40),
        key(CTRL | ALT | SHIFT, 0x0f),
    ] {
        Commands::default().add(spec().shortcut(k)).unwrap();
    }
    commands.add(spec().shortcut(first)).unwrap();
}
#[test]
fn an_exported_command_needs_an_explanation() {
    let paid = || Spec::new(Custom("shop.paid".into()), "Mark as paid", Schema::None).unwrap();
    assert_eq!(paid().exported("paid").err(), Some(Reject::Invalid));
    // Nor is it described without being exported.
    let told = paid()
        .explain("Marks them.", Effect::Changes, true)
        .unwrap();
    assert_eq!(told.action(), None);
    assert_eq!(told.note(&[], true), None);
    let told = told.exported("paid").unwrap();
    assert_eq!(told.action(), Some("paid"));
    let note = CommandNote {
        id: "paid".into(),
        label: "Mark as paid".into(),
        what: "Marks them.".into(),
        arguments: vec![],
        effect: Effect::Changes,
        undo: true,
        enabled: false,
    };
    assert_eq!(told.note(&[], false), Some(note));
}
#[test]
fn an_exported_command_keeps_the_limits_of_a_description() {
    let explained = || {
        let spec = Spec::new(Custom("shop.a".into()), "A", Schema::None).unwrap();
        spec.explain("Does it.", Effect::Shows, false).unwrap()
    };
    for action in ["", "shop paid", "Paid", "paid\n", "\"", &"a".repeat(64)] {
        assert!(explained().exported(action).is_err(), "{action}");
    }
    assert!(explained().exported(&"a".repeat(63)).is_ok());
    for what in ["", "a\nb", &"a".repeat(257)] {
        let spec = explained().explain(what, Effect::Shows, false);
        assert!(spec.is_err(), "{what}");
    }
    let longest = explained().explain(&"<".repeat(256), Effect::Shows, false);
    for name in ["", "a\tb", &"a".repeat(33)] {
        assert!(explained().argument(name).is_err(), "{name}");
    }
    // Two of one name could not be told apart, and a description has room for 8.
    let mut spec = longest.unwrap().exported("a").unwrap();
    for i in 0..8 {
        spec = spec.argument(&format!("{i}{}", "<".repeat(31))).unwrap();
    }
    assert!(spec.clone().argument("9").is_err());
    let one = explained().argument("name").unwrap();
    assert!(one.argument("name").is_err());
    // The kinds are those of the method, and there have to be as many.
    let note = spec.note(&[ArgumentKind::Flag; 8], true).unwrap();
    assert!(note.arguments.iter().all(|a| a.1 == ArgumentKind::Flag));
    let mut s = semantics::Snapshot::new(
        Surface {
            session: 1,
            generation: 1,
            window: 1,
        },
        1,
    );
    s.commands.push(note);
    assert!(s.check().is_ok());
    for many in [0, 7, 9] {
        assert_eq!(spec.note(&vec![ArgumentKind::Text; many], true), None);
    }
}
#[test]
fn whether_a_command_can_be_used_does_not_depend_on_its_argument() {
    let t = tree();
    let mut h = Editor::default();
    let custom = Custom("shop.rename".into());
    let s = Spec::new(custom, "Rename", Schema::Text).unwrap();
    let state = |h: &Editor, origin| ctx(&t).state(&s, origin, h);
    assert_eq!(state(&h, Origin::Focus), State::Unsupported);
    h.state.insert(Widget(7, 1), State::Enabled);
    assert_eq!(state(&h, Origin::Context(4)), State::Enabled);
    h.state.insert(Widget(7, 3), State::Disabled);
    assert_eq!(state(&h, Origin::Context(4)), State::Disabled);
    assert_eq!(state(&h, Origin::Context(2)), State::Enabled);
    // One that is not there any more.
    assert_eq!(state(&h, Origin::Context(99)), State::Disabled);
}
