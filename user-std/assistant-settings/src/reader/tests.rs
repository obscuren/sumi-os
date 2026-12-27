use super::*;
use std::cell::Cell;

const HOME: &str = "/home/one";
const END: u64 = 10;

fn test_name(text: &[u8]) -> Option<String> {
    choose(
        HOME,
        END,
        || 0,
        |_, _| Some(text.to_vec()),
        |apps, origin, _, _| apps.refresh(origin, []).ok(),
    )
}

#[test]
fn one_toml_string_and_no_unknown_keys() {
    assert_eq!(
        test_name("# Hello\nname = \"心-2\"\n".as_bytes()).as_deref(),
        Some("心-2")
    );
    for bad in [
        "",
        "name = 123",
        "other = \"Ada\"",
        "name = \"Ada\"\nname = \"Eve\"",
        "name = \"Ada\"\nother = 1",
        "name = \"Ada\"\n[other]",
        "name = \"Ada",
        "name = \"Ada\\nEve\"",
        "name = \"Ada!\"",
        "name = \"sUMi \"",
        "name = \"SuZuri\"",
        "name = \"Kokoro\"",
    ] {
        assert_eq!(test_name(bad.as_bytes()), None);
    }
    assert_eq!(test_name(b"name = \"Ada\"\n#\xff"), None);
}

#[test]
fn no_setting_or_invalid_setting_never_scans_apps() {
    for bytes in [None, Some(b"broken".to_vec())] {
        let name = choose(HOME, END, || 0, |_, _| bytes, |_, _, _, _| unreachable!());
        assert_eq!(name, None);
    }
}

const APP: &[u8] =
    "[application]\nid='org.example.app'\nname='Straße'\nversion='1'\nexecutable='bin/app'"
        .as_bytes();

#[test]
fn each_root_reserves_display_name_and_folder_stem() {
    for root in [Origin::System, Origin::Home] {
        for (name, expected) in [("STRASSE", None), (" café ", None), ("Pip", Some("Pip"))] {
            let got = choose(
                HOME,
                END,
                || 0,
                |_, _| Some(format!("name = \"{name}\"").into_bytes()),
                |apps, origin, _, _| {
                    if origin == root {
                        apps.refresh(origin, [Ok(("Café.app", APP))]).ok()
                    } else {
                        apps.refresh(origin, []).ok()
                    }
                },
            );
            assert_eq!(got.as_deref(), expected);
        }
    }
}

#[test]
fn either_unavailable_root_or_an_ambiguous_or_rejected_bundle_prevents_a_choice() {
    fn select(scan: impl FnMut(&mut Catalogue, Origin, &str, u64) -> Option<()>) -> Option<String> {
        choose(HOME, END, || 0, |_, _| Some(b"name = 'Pip'".to_vec()), scan)
    }
    for unavailable in [Origin::System, Origin::Home] {
        let got = select(|apps, origin, _, _| {
            if origin == unavailable {
                return None;
            }
            apps.refresh(origin, []).ok()
        });
        assert_eq!(got, None);
    }
    assert_eq!(select(|_, _, _, _| Some(())), None);
    for (folder, data) in [("Copy.app", APP), ("Bad.app", &b"bad"[..])] {
        let got = select(|apps, origin, _, _| apps.refresh(origin, [Ok((folder, data))]).ok());
        assert_eq!(got, None);
    }
}

#[test]
fn one_deadline_covers_reading_and_both_scans_even_if_the_last_call_succeeds() {
    for expire_after in 0..=3 {
        let step = Cell::new(0);
        let advance = || step.set(step.get() + 1);
        let got = choose(
            HOME,
            END,
            || {
                if step.get() >= expire_after {
                    END
                } else {
                    END - 1
                }
            },
            |_, end| {
                assert_eq!(end, END);
                advance();
                Some(b"name = 'Pip'".to_vec())
            },
            |apps, origin, _, end| {
                assert_eq!(end, END);
                advance();
                apps.refresh(origin, []).ok()
            },
        );
        assert_eq!(got, None);
        assert_eq!(step.get(), expire_after);
    }
}

#[test]
fn only_the_callers_file_and_applications_are_consulted() {
    for (home, name) in [(HOME, "Mira"), ("/home/two", "Pip")] {
        let mut roots = vec![];
        let got = choose(
            home,
            END,
            || 0,
            |path, end| {
                assert_eq!(path, format!("{home}/.config/sumi/assistant.toml"));
                assert_eq!(end, END);
                Some(format!("name = \"{name}\"").into_bytes())
            },
            |apps, origin, path, end| {
                assert_eq!(end, END);
                roots.push(path.to_string());
                apps.refresh(origin, []).ok()
            },
        );
        assert_eq!(roots, ["/applications", &format!("{home}/applications")]);
        assert_eq!(got.as_deref(), Some(name));
    }
    for bad in [
        "",
        "/",
        "/tmp/one",
        "home/x",
        "/home/..",
        "/home/",
        "/home/x/y",
        "/home/a/../b",
    ] {
        assert_eq!(
            choose(
                bad,
                END,
                || 0,
                |_, _| unreachable!(),
                |_, _, _, _| unreachable!()
            ),
            None
        );
    }
}

#[test]
fn a_foreign_file_or_synthetic_directory_is_never_used() {
    let uid = 7;
    let home = StatReply {
        uid,
        kind: kind::DIR,
        file_id: 1,
        service_id: 9,
        ..Default::default()
    };
    assert!(real_directory(home));
    assert!(!real_directory(StatReply {
        service_id: 0,
        ..home
    }));
    assert!(!real_directory(StatReply { file_id: 0, ..home }));
    assert!(!real_directory(StatReply {
        kind: kind::FILE,
        ..home
    }));
    for stat in [
        home,
        StatReply {
            kind: kind::FILE,
            uid: uid + 1,
            ..home
        },
    ] {
        assert_eq!(contents(uid, || Some(stat), |_| unreachable!()), None);
    }
}

#[test]
fn the_limit_applies_before_reading_and_changes_discard_the_file() {
    let file = StatReply {
        kind: kind::FILE,
        size: MAX_BYTES as u64,
        ..Default::default()
    };
    let large = StatReply {
        size: file.size + 1,
        ..file
    };
    assert_eq!(contents(0, || Some(large), |_| unreachable!()), None);
    assert_eq!(contents(0, || None, |_| unreachable!()), None);
    assert_eq!(contents(0, || Some(file), |_| None), None);
    assert_eq!(
        contents(0, || Some(file), |_| Some(MAX_BYTES))
            .unwrap()
            .len(),
        MAX_BYTES
    );
    for n in [MAX_BYTES - 1, MAX_BYTES + 1] {
        assert_eq!(
            contents(
                0,
                || Some(file),
                |b| {
                    assert_eq!(b.len(), MAX_BYTES + 1);
                    Some(n)
                }
            ),
            None
        );
    }
    let first = Cell::new(true);
    let stat = || {
        Some(if first.replace(false) {
            file
        } else {
            StatReply {
                mtime_ns: 1,
                ..file
            }
        })
    };
    assert_eq!(contents(0, stat, |_| Some(MAX_BYTES)), None);
}
