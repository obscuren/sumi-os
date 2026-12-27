//! Drive the real Kami view and substitute only the replies from appd.
use super::*;
use crate::view::skills::{CARD, FILE, NEXT, REFRESH, REVIEW, TURN_OFF, TURN_ON};
use crate::window::personal::Page;
use kami::keys::{END as LAST, SPACE};
use sumi::lifecycle::Event;

const NAME: &str = "test-note";
const NOTE: &str =
    "---\nname: test-note\ndescription: Format a handover note.\n---\nUse a short heading.\n";

fn open(rig: &mut Rig) {
    rig.click(WHO);
    rig.key(LAST);
    rig.key(RETURN);
    rig.follows();
    assert!(rig.there(SKILLS));
    assert!(!rig.there(ASK) && !rig.there(FIELD));
}

fn browser(width: u32, at: At, count: usize) -> Rig {
    // Let the listing alone decide whether this model has tools. Some
    // checks change it between two visits to Skills.
    let mut desk = tools::desk();
    desk.fake = Fake::new();
    let mut rig = Rig::panel(desk.answers(vec![text("Done."), END]), width);
    rig.window = rig.window.with_skills(recipes(count));
    rig.moves(at);
    rig.opens();
    rig.types("My draft");
    open(&mut rig);
    rig
}

fn reply(rig: &mut Rig, file: Option<&str>) {
    let (read, done) = rig.window.personal_request().unwrap();
    assert!(rig.window.personal_request().is_none());
    done(read.run(
        |_| Some(vec![NAME.into()]),
        |name, _| {
            assert_eq!(name, NAME);
            file.map(|file| file.as_bytes().to_vec())
        },
    ));
    rig.run();
}

fn available(rig: &mut Rig) {
    reply(rig, Some(NOTE));
    assert!(rig.sees("test-note  ·  Personal  ·  Off"));
    assert!(rig.window.shown().contains("Personal available"));
}

fn enabled(at: At) -> Rig {
    let mut rig = browser(1280, at, 2);
    available(&mut rig);
    rig.click(REVIEW);
    rig.click(TURN_ON);
    on(&mut rig);
    rig
}

fn send(rig: &mut Rig, job: crate::Job, file: Option<&str>) {
    let ticket = job.ticket();
    job.run_with_reader(
        &rig.desk.fake,
        None,
        |_, _| file.map(|text| text.as_bytes().to_vec()),
        |heard| {
            rig.window.heard(ticket, heard);
            true
        },
    );
    rig.window.done(ticket);
}

fn review(rig: &mut Rig) {
    assert!(rig.window.shown().contains("Personal review"));
    let drawn = rig.draw().concat().replace("\\u{20}", " ");
    assert!(drawn.ends_with(&NOTE.replace('\n', "\\n")), "{drawn}");
    assert!(
        rig.whole(CARD) && rig.whole(FILE) && rig.whole(TURN_ON),
        "{:?}",
        rig.draw()
    );
    assert!(rig.sees("Turn on starts a new conversation"));
    assert!(!rig.there(ASK) && !rig.there(FIELD));
    assert!(!rig.window.skills().is_personal(NAME));
    let description = format!("{:?}", nodes(rig));
    for private in [NAME, "handover", "short heading", "My draft"] {
        assert!(!description.contains(private));
        assert!(!rig.window.shown().contains(private));
    }
}

#[test]
fn each_page_needs_a_fresh_press_after_it_was_read_and_resize_skips_nothing() {
    let mut rig = browser(1280, READING, 2);
    let long = format!("{NOTE}{}  café \\n\n", "a".repeat(8150));
    reply(&mut rig, Some(&long));
    rig.click(REVIEW);
    let mut viewed = String::new();
    for i in 0..50 {
        let Page::Review(_, offset) = rig.window.skills_page() else {
            panic!("lost review at {i}");
        };
        assert_eq!(viewed.len(), offset);
        assert!(rig.whole(CARD) && rig.whole(FILE));
        let more = rig.there(NEXT);
        let key = if more { NEXT } else { TURN_ON };
        assert_eq!(rig.there(TURN_ON), !more);
        // A fast click, a held key or Space cannot advance to another page.
        rig.after(499);
        rig.press_now(key);
        rig.scene.key(RETURN, 0, true);
        rig.key(SPACE);
        assert!(matches!(rig.window.skills_page(), Page::Review(_, at) if offset == at));
        let lines = rig.draw();
        let file = lines
            .iter()
            .skip_while(|line| !line.contains("character code."))
            .skip(1);
        let page = file.cloned().collect::<String>().replace("\\u{20}", " ");
        if more {
            viewed.push_str(&page.replace("\\n", "\n"));
            rig.click(NEXT);
            if i == 0 {
                rig.resize(1920, 222);
            }
        } else {
            assert!(page.ends_with(r"  caf\u{e9} \\n\n"), "{page}");
            assert_eq!(
                page,
                long[offset..]
                    .replace('\\', "\\\\")
                    .replace('é', r"\u{e9}")
                    .replace('\n', "\\n")
            );
            rig.click(TURN_ON);
            reply(&mut rig, Some(&long));
            assert!(rig.window.skills().is_personal(NAME));
            return;
        }
    }
    panic!("no final page");
}

#[test]
fn a_press_for_the_old_picture_cannot_enable_after_a_resize_or_a_reload() {
    let mut rig = browser(1280, READING, 2);
    available(&mut rig);
    rig.click(REVIEW);
    let rect = rig.place(TURN_ON);
    let at = (rect.x + 5, rect.y + 5);
    rig.after(499);
    rig.mouse(at, true);
    rig.after(500);
    rig.mouse(at, false);
    review(&mut rig);
    rig.after(500);
    rig.mouse(at, true);
    rig.resize(1280, 240);
    rig.mouse(at, false);
    rig.press_now(TURN_ON);
    review(&mut rig);
    rig.resize(220, 100);
    assert!(!rig.there(TURN_ON) && !rig.there(NEXT) && rig.whole(BACK));
    rig.key(ESCAPE);
    rig.resize(1280, 222);
    available(&mut rig);
    let version = rig.window.version();
    rig.click(REFRESH);
    available(&mut rig);
    rig.window.review(version, NAME);
    assert!(!rig.there(FILE) && rig.window.personal_request().is_none());
}

#[test]
fn a_conversation_must_be_empty_and_the_model_must_have_tools_to_enable() {
    for history in [true, false] {
        let mut rig = browser(1280, READING, 2);
        rig.click(BACK);
        if history {
            rig.ask(" now");
            assert_eq!(rig.asked(), 1);
        } else {
            rig.desk.models = Ok(listing(mac()));
            rig.opens();
        }
        open(&mut rig);
        available(&mut rig);
        rig.click(REVIEW);
        assert!(rig.sees(if history {
            "Choose New conversation"
        } else {
            "model with tools"
        }));
        assert!(!rig.there(TURN_ON));
        rig.key(TAB);
        rig.key(RETURN);
        assert!(!rig.window.skills().is_personal(NAME));
        assert_eq!(rig.asked(), usize::from(history));
    }
}

#[test]
fn turn_off_works_after_a_question_and_even_when_the_model_loses_tools() {
    let mut rig = enabled(READING);
    rig.click(BACK);
    let job = rig.ask_only(" now");
    send(&mut rig, job, Some(NOTE));
    rig.run();
    assert_eq!(rig.asked(), 1);
    rig.desk.models = Ok(listing(mac()));
    rig.opens();
    open(&mut rig);
    reply(&mut rig, Some(NOTE));
    assert!(rig.sees("Off here") && rig.sees("Approved for models with tools"));
    rig.click(REVIEW);
    assert!(rig.sees("Turn off clears this conversation"));
    assert!(!rig.window.face().turns.is_empty());
    rig.go_to(TURN_OFF);
    rig.key(RETURN);
    assert!(!rig.window.skills().is_personal(NAME));
    assert!(rig.window.face().turns.is_empty());
    assert_eq!(rig.asked(), 1);
}

#[test]
fn unreadable_or_conflicting_files_cannot_displace_system_recipes() {
    for count in [2, 24] {
        let mut rig = browser(1280, READING, count);
        let (request, done) = rig.window.personal_request().unwrap();
        done(request.run(
            |_| Some(vec!["recipe-00".into(), "bad".into(), NAME.into()]),
            |name, _| {
                if name == "bad" {
                    None
                } else {
                    Some(NOTE.replace(NAME, name).into_bytes())
                }
            },
        ));
        rig.run();
        assert!(rig.sees("Invalid or unreadable file") && rig.sees("Name already in use"));
        assert!(!rig.there(REVIEW) && !rig.there(REVIEW + 1));
        assert_eq!(rig.there(REVIEW + 2), count < 24);
        assert_eq!(
            rig.window.skills().get("recipe-00"),
            Some("Private test steps.")
        );
        assert!(!format!("{:?}", nodes(&mut rig)).contains(NAME));
    }
}

#[test]
fn closing_or_losing_focus_invalidates_the_background_read() {
    for checking in [true, false] {
        for cancel in [0, 1, 2, 3, 4] {
            let mut rig = browser(1280, READING, 2);
            if checking {
                available(&mut rig);
                rig.click(REVIEW);
                rig.click(TURN_ON);
            }
            let (request, done) = rig.window.personal_request().unwrap();
            let files = request.run(
                |_| Some(vec![NAME.into()]),
                |_, _| Some(NOTE.as_bytes().to_vec()),
            );
            match cancel {
                0 => rig.click(BACK),
                1 => rig.window.event(&Event::DidResignActive),
                2 => rig.moves(Closed),
                3 => rig.window.new_conversation(),
                _ => rig.window.event(&Event::WillClose),
            }
            if cancel == 1 {
                rig.opens();
                open(&mut rig);
            }
            done(files);
            assert!(!rig.window.skills().is_personal(NAME));
            assert!(!rig.window.shown().contains("Personal available"));
            assert_eq!(rig.asked(), 0);
        }
    }
    let mut rig = browser(1280, READING, 2);
    let (request, _) = rig.window.personal_request().unwrap();
    rig.key(ESCAPE);
    assert!(
        request
            .run(|_| panic!("cancelled"), |_, _| unreachable!())
            .is_none()
    );
}

#[test]
fn the_header_body_and_last_newline_must_still_match_at_turn_on() {
    for changed in [
        None,
        Some(NOTE.replace("handover", "delivery")),
        Some(NOTE.replace("short", "long")),
        Some(NOTE.trim_end().to_owned()),
    ] {
        let mut rig = browser(1280, READING, 2);
        available(&mut rig);
        rig.click(REVIEW);
        rig.click(TURN_ON);
        reply(&mut rig, changed.as_deref());
        assert!(!rig.window.skills().is_personal(NAME));
        reply(&mut rig, changed.as_deref());
        assert!(rig.sees("stayed off"));
        assert!(rig.sees("recipe-00  ·  Sumi  ·  On"));
        assert!(!rig.there(TURN_ON));
    }
}

#[test]
fn a_changed_removed_or_denied_file_invalidates_the_old_approval_on_refresh() {
    for case in 0..4 {
        let mut rig = enabled(READING);
        rig.click(REFRESH);
        let (request, done) = rig.window.personal_request().unwrap();
        done(request.run(
            |_| match case {
                0 => None,
                1 => Some(vec![]),
                _ => Some(vec![NAME.into()]),
            },
            |_, _| (case == 2).then(|| NOTE.trim_end().as_bytes().to_vec()),
        ));
        rig.run();
        assert!(rig.sees("turned off") && rig.sees("recipe-00  ·  Sumi  ·  On"));
        assert!(!rig.window.skills().is_personal(NAME));
        assert!(!rig.window.face().rules.as_deref().unwrap().contains(NAME));
    }
}

#[test]
fn the_last_check_before_asking_can_expire_an_approval_and_restore_the_draft() {
    let mut rig = enabled(READING);
    rig.click(BACK);
    let job = rig.ask_only(" changes");
    send(&mut rig, job, None);
    rig.run();
    assert!(rig.window.shown().contains("Personal expired"));
    assert!(!rig.window.skills().is_personal(NAME));
    assert_eq!(rig.field(), "My draft changes");
    assert_eq!(rig.asked(), 0);
}

#[test]
fn private_summaries_and_steps_stay_out_of_window_descriptions_even_after_expiry() {
    let mut rig = enabled(At::Window);
    rig.click(BACK);
    rig.resize(1280, 1600);
    rig.click(SHOW);
    if !rig.sees("Format a handover note.") {
        rig.go_to(crate::view::PARTS + 6);
        rig.key(LAST);
    }
    assert!(rig.sees("Format a handover note."));
    let description = format!("{:?}", nodes(&mut rig));
    assert!(!description.contains(NAME) && !description.contains("handover"));
    rig.click(SHOW);
    rig.click(FIELD);

    let read = Ok(Piece::Call(sumi_ai::Call {
        number: 1,
        name: "skill".into(),
        arguments: r#"{"name":"test-note"}"#.into(),
    }));
    rig.desk.fake = Fake::new()
        .with_models(rig.desk.models.as_ref().unwrap().models.clone())
        .answers(vec![read, END])
        .answers(vec![text("Finished."), END]);
    let job = rig.ask_only(" now");
    send(&mut rig, job, Some(NOTE));
    let next = rig.window.job().unwrap();
    send(&mut rig, next, Some(NOTE));
    rig.run();
    rig.click(crate::trail::STEPS);
    for expired in [false, true] {
        if expired {
            rig.click(FIELD);
            let job = rig.ask_only("Again?");
            send(&mut rig, job, None);
            rig.run();
            assert!(!rig.window.skills().is_personal(NAME));
        }
        assert!(rig.sees("Use a short heading."));
        let description = format!("{:?}", nodes(&mut rig));
        assert!(description.contains("Finished."));
        assert!(!description.contains(NAME) && !description.contains("short heading"));
    }
}

fn on(rig: &mut Rig) {
    assert!(!rig.window.skills().is_personal(NAME));
    reply(rig, Some(NOTE));
    assert!(rig.window.skills().is_personal(NAME));
    reply(rig, Some(NOTE));
    assert!(rig.sees("test-note  ·  Personal  ·  On"));
    assert!(rig.window.shown().contains("Personal on"));
    assert!(
        rig.window
            .face()
            .rules
            .as_deref()
            .unwrap()
            .contains("Format a handover note.")
    );
    assert_eq!(rig.asked(), 0);
}

#[test]
fn the_guest_keys_review_and_enable_one_complete_file() {
    for width in [1280, 1920] {
        let mut rig = browser(width, Runner(65), 2);
        available(&mut rig);
        assert!(rig.whole(REVIEW));
        rig.key(TAB);
        assert_eq!(rig.scene.focused(), rig.scene.id(REVIEW));
        rig.key(RETURN);
        review(&mut rig);
        rig.key(TAB);
        assert_eq!(rig.scene.focused(), rig.scene.id(TURN_ON));
        rig.key(RETURN);
        on(&mut rig);
        rig.key(ESCAPE);
        assert_eq!(rig.field(), "My draft");
        assert_eq!(rig.scene.focused(), rig.scene.id(FIELD));
        rig.key(RETURN);
        assert!(!rig.asks());
        rig.key(ESCAPE);
        assert_eq!(rig.asked_for(), Some(Closed));
    }
}

#[test]
fn pointer_review_works_in_a_small_window_and_without_system_recipes() {
    for (width, height, at) in [
        (1280, 222, READING),
        (1920, 222, READING),
        (400, 360, At::Window),
    ] {
        let mut rig = browser(width, at, 0);
        rig.resize(width, height);
        available(&mut rig);
        rig.click(REVIEW);
        review(&mut rig);
        rig.click(TURN_ON);
        on(&mut rig);
        rig.click(REVIEW);
        assert!(rig.sees("Turn off clears this conversation"));
        rig.click(TURN_OFF);
        assert!(!rig.window.skills().is_personal(NAME));
        available(&mut rig);
        rig.click(BACK);
        assert_eq!(rig.field(), "My draft");
        assert_eq!(rig.asked(), 0);
    }
}
