//! A model that asks for the weather does not decide what goes to the web.

use std::time::Duration;

use super::tools::{call, desk, last, results, with_tools};
use super::window::Rig;
use super::*;
use crate::did;
use crate::online::{DECLINE, NEXT, SEND, WEB_SLIP};
use crate::panel::WHO;
use crate::view::{FIELD, LABELS};
use kami::keys::{RETURN, SHIFT, SPACE};
use sumi_ai::{Call, WebText};
use sumi_proto::web::Ask;

pub(super) fn query(words: &str) -> sumi_ai::Result<Piece> {
    Ok(Piece::Call(Call {
        number: 1,
        name: "WebSearch".into(),
        arguments: format!(r#"{{"query":"{words}"}}"#),
    }))
}

fn sun() -> sumi_ai::Result<WebText> {
    Ok(WebText {
        text: "Sun.".into(),
        cut: false,
    })
}

fn online() -> Desk {
    let mut desk = desk();
    desk.fake = desk.fake.web(sun()).web(sun()).web(sun());
    desk
}

fn first() -> Desk {
    let mut desk = online()
        .answers(vec![query("Amsterdam weather"), END])
        .answers(vec![text("Clear."), END]);
    desk.front();
    desk.ask("Weather?");
    desk
}

fn send(desk: &mut Desk) -> Ticket {
    let ticket = desk.kokoro.web_slip().unwrap().ticket;
    let acts = desk.kokoro.send_to_web(ticket);
    desk.run(acts);
    ticket
}

pub(super) fn the_name_is_private_even_after_new() {
    let reason = "The model knows the name you chose for your assistant.";
    // The guest check declines the very first search without reading a window.
    let mut rig = Rig::panel(online().answers(vec![query("Amsterdam"), END]), 1280);
    rig.window.draws(Source(|| Some([18, 6, 22, 12])));
    rig.moves(kami::At::Runner(65));
    rig.opens();
    rig.ask("call search Amsterdam");
    rig.follows();
    assert!(rig.whole(WEB_SLIP) && rig.sees(reason));
    assert!(rig.window.shown().contains("Web asks again"));
    guest(&rig);
    rig.click(DECLINE);
    rig.run();
    assert!(rig.window.shown().contains("Web refused"));
    assert!(rig.desk.fake.web_asked().is_empty());

    let mut desk = online();
    desk.kokoro.random = Source(|| Some([18, 6, 22, 12]));
    desk.front();
    for sent in 0..2 {
        desk = desk
            .answers(vec![query("weather"), END])
            .answers(vec![fetch(A, 1), END])
            .answers(vec![text("Done."), END]);
        desk.ask("Weather?");
        assert!(desk.read.is_empty());
        assert_eq!(
            desk.kokoro.web_slip().unwrap().private.as_deref(),
            Some(reason)
        );
        assert_eq!(desk.fake.web_asked().len(), sent);
        send(&mut desk);
        assert!(!desk.kokoro.online.allowed);
        let next = desk.kokoro.web_slip().unwrap();
        assert_eq!(next.gets, A);
        assert_eq!(next.private.as_deref(), Some(reason));
        assert_eq!(desk.fake.web_asked().len(), sent + 1);
        let acts = desk.kokoro.dont_send(next.ticket);
        desk.run(acts);
        assert_eq!(desk.fake.web_asked().len(), sent + 1);
        let acts = desk.kokoro.new_conversation();
        desk.run(acts);
    }
    personal_summaries_need_a_press_each_time_even_after_new();
}

#[test]
fn personal_summaries_need_a_press_each_time_even_after_new() {
    let mut desk = online();
    desk.kokoro.random = Source(|| Some([18, 6, 22, 12]));
    desk.front();
    assert!(desk.kokoro.enable_personal(skills::notes()));
    for sent in 0..2 {
        desk = desk
            .answers(vec![query("public"), END])
            .answers(vec![fetch(A, 1), END])
            .answers(vec![text("Done."), END]);
        desk.ask("Question?");
        assert_eq!(desk.fake.web_asked().len(), sent);
        let slip = desk.kokoro.web_slip().unwrap();
        assert!(slip.private.as_ref().unwrap().contains("personal skills"));
        assert!(desk.read.is_empty());
        send(&mut desk);
        assert!(!desk.kokoro.online.allowed);
        let next = desk.kokoro.web_slip().unwrap();
        assert_eq!(next.gets, A);
        assert!(next.private.is_some());
        let acts = desk.kokoro.dont_send(next.ticket);
        desk.run(acts);
        assert_eq!(desk.fake.web_asked().len(), sent + 1);
        let acts = desk.kokoro.new_conversation();
        desk.run(acts);
        assert!(desk.kokoro.skills().is_personal("notes"));
    }
}

#[test]
fn withdrawing_a_recipe_cancels_the_waiting_web_request() {
    let mut desk = online().answers(vec![query("private"), END]);
    desk.front();
    assert!(desk.kokoro.enable_personal(skills::notes()));
    desk.ask("Question?");
    let ticket = desk.kokoro.web_slip().unwrap().ticket;
    assert!(desk.kokoro.disable_personal("notes"));
    assert!(desk.kokoro.web_slip().is_none());
    assert!(desk.kokoro.send_to_web(ticket).is_empty());
    assert!(desk.fake.web_asked().is_empty());
    assert!(!desk.kokoro.online.allowed);
    assert!(!last(&desk).goes);
    assert!(desk.kokoro.enter().is_empty());
}

#[test]
fn the_first_call_asks() {
    let mut desk = first();
    let slip = desk.kokoro.web_slip().unwrap();
    assert_eq!(
        (slip.who.as_str(), slip.gets.as_str()),
        ("html.duckduckgo.com", "Amsterdam weather")
    );
    assert!(desk.fake.web_asked().is_empty());
    assert!(desk.read.is_empty());
    let ticket = send(&mut desk);
    assert!(desk.kokoro.send_to_web(ticket).is_empty());
    assert_eq!(
        desk.fake.web_asked(),
        [Ask::Lookup {
            words: "Amsterdam weather".into()
        }]
    );
    assert!(results(&desk)[0].contains("Sun."));
    assert_eq!(
        did(last(&desk)).unwrap(),
        "1 step. Asked html.duckduckgo.com. Nothing was changed."
    );
}

pub(super) fn fetch(url: &str, part: u32) -> sumi_ai::Result<Piece> {
    Ok(Piece::Call(Call {
        number: 1,
        name: "WebFetch".into(),
        arguments: format!(r#"{{"url":"{url}","part":{part}}}"#),
    }))
}

#[test]
fn the_guest_can_approve_once_then_the_model_can_choose_a_page() {
    let desk = online()
        .answers(vec![query("Amsterdam"), END])
        .answers(vec![fetch("https://page.example/a", 1), END])
        .answers(vec![text("Clear."), END]);
    let mut rig = Rig::panel(desk, 1280);
    rig.moves(kami::At::Runner(65));
    rig.opens();
    rig.types("call search Amsterdam");
    rig.key(RETURN);
    rig.follows();
    rig.run();
    rig.draw();
    rig.follows();
    guest(&rig);
    assert!(rig.whole(WEB_SLIP));
    rig.click(SEND);
    rig.run();
    rig.follows();
    let face = rig.window.face();
    assert!(rig.whole(WHO));
    assert_eq!(
        face.turns.last().unwrap().did.as_deref(),
        Some("2 steps. Asked html.duckduckgo.com, page.example. Nothing was changed.")
    );
}

#[test]
fn the_guest_can_refuse_a_page_after_a_window_read() {
    let desk = online()
        .answers(vec![call("windows"), END])
        .answers(vec![text("Windows"), END])
        .answers(vec![fetch("https://page.example/b", 1), END])
        .answers(vec![text("Clear."), END]);
    let mut rig = Rig::panel(desk, 1280);
    rig.moves(kami::At::Runner(65));
    rig.opens();
    rig.ask("call windows");
    rig.draw();
    rig.follows();
    rig.ask("call fetch https://page.example/b");
    rig.draw();
    rig.follows();
    guest(&rig);
    assert!(rig.whole(WEB_SLIP));
    assert!(rig.window.shown().contains("Web asks again"));
    rig.click(DECLINE);
    rig.run();
    rig.follows();
    assert!(rig.whole(WHO));
    assert!(rig.window.shown().contains("Web refused"));
    assert!(rig.desk.fake.web_asked().is_empty());
}

/// Where the guest check presses in the panel.
fn guest(rig: &Rig) {
    for (key, x, y) in [(SEND, 55, 132), (DECLINE, 106, 132), (WHO, 84, 185)] {
        let r = rig.place(key);
        assert!(
            r.x < x && x < r.x + r.w as i32 && r.y < y && y < r.y + r.h as i32,
            "{r:?}"
        );
    }
}

const A: &str = "https://page.example/a";
const B: &str = "https://page.example/b";

#[test]
fn the_web_is_offered_only_when_the_service_is_there() {
    let mut desk = desk().answers(vec![text("No tools."), END]);
    desk.front();
    assert!(!desk.kokoro.rules().unwrap().contains("WebSearch"));
    desk.fake = desk.fake.web(sun());
    desk.ask("Where?");
    assert!(desk.kokoro.rules().unwrap().contains("WebSearch"));
    desk.fake = Fake::new().with_tools().answers(vec![text("No web."), END]);
    desk.ask("Search again");
    assert!(!desk.kokoro.rules().unwrap().contains("WebSearch"));
    assert!(desk.fake.web_asked().is_empty());
}

#[test]
fn titles_cancel_permission_even_between_two_calls_of_one_answer() {
    let mut second = fetch(B, 1);
    let Ok(Piece::Call(c)) = &mut second else {
        unreachable!()
    };
    c.number = 2;
    let mut desk = online()
        .answers(vec![query("weather"), END])
        .answers(vec![text("Sun."), END])
        .answers(vec![call("windows"), second, END])
        .answers(vec![query("again"), END])
        .answers(vec![text("Done."), END])
        .answers(vec![fetch(A, 1), END])
        .answers(vec![text("Page."), END]);
    desk.set(1, Ok(Inside::new()));
    desk.front();
    desk.ask("Check the web");
    send(&mut desk);
    desk.ask("Which windows?");
    let slip = desk.kokoro.web_slip().unwrap();
    assert_eq!(
        slip.private.as_deref(),
        Some("This conversation knows which windows are open.")
    );
    assert_eq!(slip.gets, B);
    assert_eq!(desk.fake.web_asked().len(), 1);
    let old = send(&mut desk);
    assert!(desk.kokoro.send_to_web(old).is_empty());
    assert_eq!(desk.kokoro.web_slip().unwrap().gets, "again");
    assert_eq!(desk.fake.web_asked().len(), 2);
    send(&mut desk);
    assert_eq!(desk.fake.web_asked().len(), 3);
    desk.kokoro.remove(0);
    desk.ask(A);
    assert_eq!(desk.kokoro.web_slip().unwrap().gets, A);
    assert_eq!(desk.fake.web_asked().len(), 3);
}

#[test]
fn earlier_plain_turns_are_private_even_after_switching_models() {
    let mut desk = Desk::opened().answers(vec![text("Private."), END]);
    desk.ask("My orders?");
    desk.fake = Fake::new()
        .with_tools()
        .web(sun())
        .web(sun())
        .answers(vec![query("orders"), END])
        .answers(vec![query("again"), END]);
    desk.models = Ok(with_tools(vec![mac()]));
    desk.front();
    desk.ask("Find out");
    desk.enter();
    assert!(
        desk.kokoro
            .web_slip()
            .unwrap()
            .private
            .as_deref()
            .unwrap()
            .contains("Print Shop")
    );
    send(&mut desk);
    assert!(desk.kokoro.web_slip().unwrap().private.is_some());
    assert_eq!(desk.fake.web_asked().len(), 1);
}

#[test]
fn refusing_once_stops_the_model_trying_again() {
    let mut desk = online()
        .answers(vec![query("first"), END])
        .answers(vec![fetch(A, 1), END]);
    desk.front();
    desk.ask("Search");
    let ticket = desk.kokoro.web_slip().unwrap().ticket;
    let acts = desk.kokoro.dont_send(ticket);
    desk.run(acts);
    assert_eq!(desk.asked(), 2);
    assert!(
        results(&desk)
            .iter()
            .any(|text| text.contains(sumi_ai::SAID_NO))
    );
    assert!(desk.kokoro.web_slip().is_none());
    assert!(desk.fake.web_asked().is_empty());
    assert!(desk.kokoro.send_to_web(ticket).is_empty());
}

#[test]
fn a_new_question_stop_and_new_all_cancel_the_slip() {
    for action in 0..3 {
        let mut desk = first();
        let ticket = desk.kokoro.web_slip().unwrap().ticket;
        assert!(desk.kokoro.web_answer(ticket, sun()).is_empty());
        match action {
            0 => desk.kokoro.stop(),
            1 => {
                let acts = desk.kokoro.new_conversation();
                desk.run(acts);
            }
            _ => {
                desk.ask("A new question");
                assert_eq!(desk.asked(), 2);
            }
        }
        assert!(desk.kokoro.web_slip().is_none());
        assert!(desk.kokoro.online.warning().is_none());
        if action == 0 {
            assert_eq!(did(last(&desk)).unwrap(), super::tools::NOTHING);
        }
        assert!(desk.kokoro.send_to_web(ticket).is_empty());
        assert!(desk.fake.web_asked().is_empty());
    }
}

#[test]
fn stop_and_new_interrupt_the_approved_request_and_ignore_late_replies() {
    for new in [false, true] {
        let mut desk = first();
        let offered = desk.kokoro.web_slip().unwrap().ticket;
        let acts = desk.kokoro.send_to_web(offered);
        let [
            Act::Run {
                ticket,
                what: Wants::Web(_),
            },
        ] = &acts[..]
        else {
            panic!("{acts:?}")
        };
        let stop = desk.kokoro.web_stop(*ticket).unwrap();
        assert!(!stop.stopped());
        if new {
            let acts = desk.kokoro.new_conversation();
            desk.run(acts);
        } else {
            desk.kokoro.stop();
        }
        assert!(stop.stopped());
        assert!(desk.kokoro.web_answer(*ticket, sun()).is_empty());
        if new {
            assert!(desk.kokoro.online.warning().is_none());
        } else {
            assert_eq!(
                did(last(&desk)).unwrap(),
                "Tried to ask html.duckduckgo.com. Nothing was changed."
            );
            assert!(
                desk.kokoro
                    .online
                    .warning()
                    .unwrap()
                    .contains("tried to reach html.duckduckgo.com")
            );
        }
        assert_eq!(desk.asked(), 1);
    }
}

#[test]
fn first_parts_always_ask_and_later_parts_stay_local_even_after_a_window_read() {
    let mut desk = desk();
    let page = WebText {
        text: format!("{}the rest", "x".repeat(12 * 1024)),
        cut: true,
    };
    desk.fake = desk.fake.web(Ok(page)).web(sun());
    let mut desk = desk
        .answers(vec![fetch(A, 1), END])
        .answers(vec![text("Start."), END])
        .answers(vec![call("windows"), END])
        .answers(vec![text("Windows."), END])
        .answers(vec![fetch(A, 2), END])
        .answers(vec![text("End."), END])
        .answers(vec![fetch(B, 2), END])
        .answers(vec![text("Missing."), END])
        .answers(vec![fetch(A, 1), END])
        .answers(vec![text("Fresh."), END]);
    desk.front();
    desk.ask(A);
    send(&mut desk);
    assert!(results(&desk)[0].contains("Part 1 of 2"));
    assert!(last(&desk).steps[0].beside.contains("left out"));
    desk.ask("List");
    desk.ask("Continue");
    assert!(results(&desk)[0].contains("the rest"));
    assert!(did(last(&desk)).unwrap().contains("From memory"));
    desk.ask("Another part");
    assert!(results(&desk)[0].contains("first part"));
    assert_eq!(desk.fake.web_asked().len(), 1);
    desk.ask("Refresh");
    assert_eq!(desk.kokoro.web_slip().unwrap().gets, A);
    send(&mut desk);
    assert_eq!(desk.fake.web_asked().len(), 2);
}

fn asks(call: sumi_ai::Result<Piece>) -> Rig {
    let mut rig = Rig::new(
        online()
            .answers(vec![call, END])
            .answers(vec![text("Answer."), END]),
    );
    rig.resize(800, 640);
    rig.opens();
    rig.ask("Search");
    rig
}

#[test]
fn only_a_deliberate_press_after_the_whole_slip_sends() {
    let mut rig = asks(query("Amsterdam"));
    assert_eq!(rig.scene.focused(), rig.scene.id(FIELD));
    rig.types("a");
    rig.after(499);
    rig.press_now(SEND);
    assert!(rig.window.job().is_none());
    rig.go_to(SEND);
    rig.key(SPACE);
    assert!(rig.sees("Press Return or click to send."));
    rig.scene.key(RETURN, SHIFT, false);
    rig.scene.key(RETURN, 0, true);
    assert!(rig.window.job().is_none());
    rig.key(RETURN);
    rig.run();
    assert_eq!(rig.desk.fake.web_asked().len(), 1);
}

#[test]
fn a_long_request_requires_every_part_even_after_a_resize() {
    let url = format!("{A}/{}end", "abc".repeat(180));
    let mut rig = asks(fetch(&url, 1));
    rig.resize(600, 214);
    assert!(!rig.whole(WEB_SLIP));
    rig.click(NEXT);
    rig.resize(800, 640);
    let mut all = String::new();
    for _ in 0..6 {
        let slip = rig.window.face().web.clone().unwrap();
        assert_eq!(slip.offset, all.len().div_ceil(144));
        let next = if rig.there(NEXT) { NEXT } else { SEND };
        rig.press_now(next);
        assert_eq!(rig.window.face().web.as_ref().unwrap().offset, slip.offset);
        assert!(rig.whole(WEB_SLIP));
        all.push_str(slip.shown());
        rig.click(next);
        if next == SEND {
            break;
        }
    }
    rig.run();
    assert_eq!(all, url);
    assert_eq!(rig.desk.fake.web_asked(), [Ask::Page { address: url }]);
}

#[test]
fn invisible_letters_and_literal_escapes_do_not_look_alike() {
    assert_eq!(crate::online::visible("a\u{202e}b"), r"a\u{202e}b");
    assert_eq!(crate::online::visible(r"a\u{202e}b"), r"a\\u{202e}b");
    let mut rig = asks(query("a\u{200b}b"));
    assert!(rig.sees(r"a\u{200b}b"));
    rig.click(SEND);
    rig.run();
    assert_eq!(
        rig.desk.fake.web_asked(),
        [Ask::Lookup {
            words: "a\u{200b}b".into()
        }]
    );
}

#[test]
fn the_label_cancels_the_permission() {
    let mut rig = Rig::new(
        online()
            .answers(vec![query("first"), END])
            .answers(vec![text("Hello"), END])
            .answers(vec![fetch(A, 1), END]),
    );
    rig.opens();
    rig.ask("Search");
    rig.click(SEND);
    rig.run();
    assert!(rig.window.shown().contains("Web ×"));
    rig.click_cross(LABELS + 1);
    assert!(!rig.window.shown().contains("Web ×"));
    rig.ask("A page");
    assert!(rig.window.face().web.is_some());
    assert_eq!(rig.desk.fake.web_asked().len(), 1);
}

#[test]
fn approval_time_does_not_count_against_the_five_minutes() {
    let mut rig = Rig::new(
        online()
            .answers(vec![query("first"), END])
            .answers(vec![fetch(A, 1), END])
            .answers(vec![text("Done."), END]),
    );
    rig.opens();
    rig.ask("Search");
    rig.now += Duration::from_secs(340);
    rig.draw();
    rig.click(SEND);
    rig.run();
    assert_eq!(rig.desk.fake.web_asked().len(), 2);
}

#[test]
fn no_service_no_slip_even_if_the_model_asks_anyway() {
    let mut desk = desk()
        .answers(vec![query("weather"), END])
        .answers(vec![text("No."), END]);
    desk.front();
    desk.ask("Will it rain?");
    assert!(!desk.kokoro.looks_up());
    assert!(desk.kokoro.web_slip().is_none());
    assert!(desk.fake.web_asked().is_empty());
}

#[test]
fn a_provider_failure_tells_the_person_and_the_model_why() {
    let mut desk = desk();
    desk.fake = desk.fake.web(Err(Error::Web(sumi_proto::web::Why::Silent)));
    let mut desk = desk
        .answers(vec![query("weather"), END])
        .answers(vec![text("No answer."), END]);
    desk.front();
    desk.ask("Will it rain?");
    send(&mut desk);
    let crate::StepState::Refused(why) = &last(&desk).steps[0].state else {
        panic!("no refusal")
    };
    assert!(why.contains("html.duckduckgo.com did not answer in time."));
    assert!(results(&desk)[0].contains(why));
}

#[test]
fn new_forgets_private_information_and_requires_one_new_approval() {
    let mut desk = online()
        .answers(vec![call("windows"), END])
        .answers(vec![query("private"), END])
        .answers(vec![query("public"), END])
        .answers(vec![fetch(B, 1), END])
        .answers(vec![text("Done"), END]);
    desk.front();
    desk.ask("My windows?");
    assert!(desk.kokoro.web_slip().unwrap().private.is_some());
    let acts = desk.kokoro.new_conversation();
    desk.run(acts);
    desk.ask("Search again");
    assert!(desk.kokoro.web_slip().unwrap().private.is_none());
    assert!(desk.fake.web_asked().is_empty());
    send(&mut desk);
    assert_eq!(desk.fake.web_asked().len(), 2);
}

#[test]
fn a_removed_window_stays_out_even_if_a_page_asks_for_it() {
    let mut desk = online()
        .answers(vec![fetch(A, 1), END])
        .answers(vec![call("windows"), END])
        .answers(vec![text("None."), END]);
    desk.front();
    desk.kokoro.remove(0);
    desk.ask("Read this page");
    send(&mut desk);
    assert!(desk.read.is_empty());
    assert!(results(&desk).last().unwrap().contains("no window"));
}

#[test]
fn web_attempts_name_the_host_without_claiming_a_lookup_succeeded() {
    for why in [
        sumi_proto::web::Why::Status(403),
        sumi_proto::web::Why::NoSuchHost,
    ] {
        let mut desk = desk();
        desk.fake = desk.fake.web(Err(Error::Web(why)));
        let mut desk = desk
            .answers(vec![fetch(A, 1), END])
            .answers(vec![text("Failed."), END]);
        desk.front();
        desk.ask("Please read this page.");
        send(&mut desk);
        assert_eq!(
            did(last(&desk)).unwrap(),
            "Tried to ask page.example. Nothing was changed."
        );
        assert!(
            desk.kokoro
                .online
                .warning()
                .unwrap()
                .contains("tried to reach page.example")
        );
    }
}

#[test]
fn web_attempts_are_separate_from_successful_steps_in_a_mixed_answer() {
    let mut desk = desk();
    desk.fake = desk
        .fake
        .web(sun())
        .web(Err(Error::Web(sumi_proto::web::Why::Status(403))));
    let mut desk = desk
        .answers(vec![query("weather"), END])
        .answers(vec![fetch(A, 1), END])
        .answers(vec![text("No page."), END]);
    desk.front();
    desk.ask("Search and read.");
    send(&mut desk);
    assert_eq!(
        did(last(&desk)).unwrap(),
        "1 step. Asked html.duckduckgo.com. Tried to ask page.example. Nothing was changed."
    );
    let warning = desk.kokoro.online.warning().unwrap();
    assert!(
        warning.contains("tried to reach page.example") && warning.contains("other sites"),
        "{warning}"
    );
}
