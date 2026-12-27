use super::*;

fn recipe(name: &str) -> Vec<u8> {
    format!("---\nname: {name}\ndescription: When needed.\n---\nDo this.").into_bytes()
}

#[test]
fn a_bad_or_overlong_listing_stops_before_reading_any_files() {
    for (name, node, count) in [
        ("../a", kind::DIR, 1),
        ("a", kind::FILE, 1),
        ("a", kind::DIR, Skills::MAX + 1),
    ] {
        let mut seen = 0;
        let result = catalogue(
            |each| {
                for _ in 0..100 {
                    seen += 1;
                    if !each(name, node) {
                        break;
                    }
                }
                Some(())
            },
            |_| panic!("unexpected read"),
        );
        assert!(result.is_none());
        assert_eq!(seen, count);
    }
}

#[test]
fn a_failed_listing_or_missing_file_discards_the_whole_set() {
    let interrupted = catalogue(
        |each| {
            assert!(each("a", kind::DIR));
            None
        },
        |_| panic!("unexpected read"),
    );
    assert!(interrupted.is_none());
    let both = |each: &mut dyn FnMut(&str, u32) -> bool| {
        assert!(each("a", kind::DIR) && each("b", kind::DIR));
        Some(())
    };
    assert!(catalogue(both, |name| (name == "a").then(|| recipe(name))).is_none());
    let skills = catalogue(both, |name| Some(recipe(name))).unwrap();
    assert_eq!(skills.get("b"), Some("Do this."));
}

#[test]
fn only_a_complete_catalogue_before_the_deadline_is_used() {
    let read = || Skills::system([("a".into(), recipe("a"))]);
    let limit = 5_000_000_000;
    assert_eq!(before(limit, || 0, read).get("a"), Some("Do this."));
    let time = std::cell::Cell::new(0);
    // The result arrived but the deadline passed during the read.
    assert!(before(limit, || time.replace(limit), read).is_empty());
}

#[test]
fn a_root_that_does_not_answer_cannot_hold_up_the_desktop() {
    let (release, stalled) = mpsc::channel();
    let skills = before(
        1,
        || 1,
        move || {
            stalled.recv_timeout(Duration::from_secs(5)).ok()?;
            Skills::system([("a".into(), recipe("a"))])
        },
    );
    assert!(skills.is_empty());
    release.send(()).unwrap();
}
