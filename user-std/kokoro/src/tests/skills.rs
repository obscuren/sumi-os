//! Only the reviewed summaries go in advance. A request can read two recipes per question.
use super::tools::{desk, last, results};
use super::*;
use crate::StepState;
use sumi_ai::{Call, Skills, WebText};

fn recipes() -> Skills {
    Skills::system(["first", "second", "third"].map(|name| {
        let file = format!(
            "---\nname: {name}\ndescription: Help with {name}.\n---\nUse {name} carefully.\n"
        );
        (name.into(), file.into_bytes())
    }))
    .unwrap()
}

fn skill(number: u16, name: &str) -> sumi_ai::Result<Piece> {
    Ok(Piece::Call(Call {
        number,
        name: "skill".into(),
        arguments: format!(r#"{{"name":"{name}"}}"#),
    }))
}

#[test]
fn the_catalogue_and_one_requested_recipe_go_at_different_steps() {
    let mut desk = desk()
        .answers(vec![skill(1, "first"), END])
        .answers(vec![text("Done."), END])
        .answers(vec![text("Yes."), END]);
    desk.kokoro.set_skills(recipes());
    desk.front();
    assert!(desk.kokoro.skills_enabled());
    let shown = desk.kokoro.rules().unwrap();
    assert!(shown.contains("Help with first."));
    assert!(!shown.contains("Use first carefully."));
    assert_eq!(desk.asked(), 0);
    // Even another window handle cannot replace the recipes after startup.
    desk.kokoro.set_skills(Skills::default());
    desk.ask("Help?");
    assert!(desk.read.is_empty());
    assert_eq!(desk.asked(), 2);
    {
        let requests = desk.fake.asked();
        for ask in &requests {
            let rules = ask.turns().next().unwrap().1;
            assert_eq!(rules.replace("K7QD", "CODE"), &*shown);
        }
        let first = requests[0].turns().map(|(_, t)| t).collect::<String>();
        for excluded in ["Print Shop", "Orders", "Use first carefully."] {
            assert!(!first.contains(excluded));
        }
    }
    let told = results(&desk);
    assert_eq!(told.len(), 1);
    assert!(told[0].contains("Use first carefully."));
    assert!(!told[0].contains("Use second carefully."));
    let step = &last(&desk).steps[0];
    assert!(step.says.contains("Sumi") && step.says.contains("first"));
    assert_eq!(step.state, StepState::Done);
    assert_eq!(&*step.went, told[0]);
    assert!(step.taken);
    desk.ask("Again?");
    assert!(results(&desk).is_empty());
    assert_eq!(desk.kokoro.rules().unwrap(), shown);
}

#[test]
fn a_listed_skill_stays_callable_when_the_first_code_would_hide_its_text() {
    thread_local!(static DRAWN: std::cell::Cell<u8> = const { std::cell::Cell::new(0) });
    for (name, summary, body) in [
        ("k-7qd", "Help.", "Steps."),
        // The last letter of the JSON key "name" counts too.
        ("7qd", "Help.", "Steps."),
        ("first", "Help with K7QD.", "Steps."),
        ("first", "Help.", "Read K7QD."),
    ] {
        let file = format!("---\nname: {name}\ndescription: {summary}\n---\n{body}");
        let mut desk = desk()
            .answers(vec![skill(1, name), END])
            .answers(vec![text("Done."), END]);
        desk.kokoro
            .set_skills(Skills::system([(name.into(), file.into_bytes())]).unwrap());
        DRAWN.set(if name == "7qd" { 1 } else { 0 });
        desk.kokoro.random = Source(|| {
            match DRAWN.replace(2) {
                0 => (FIXED.0)(),           // K7QD
                1 => Some([12, 5, 21, 11]), // E7QD
                _ => Some([18, 6, 22, 12]),
            }
        });
        desk.front();
        desk.ask("Help?");
        assert_eq!(last(&desk).steps.len(), 1, "{name}");
        assert_eq!(last(&desk).steps[0].state, StepState::Done);
        assert_eq!(results(&desk), [format!("Sumi skill {name}:\n{body}")]);
    }
}

#[test]
fn two_recipes_across_a_batch_and_a_later_request_then_a_fresh_limit() {
    for batch in [false, true] {
        let desk = desk().answers(if batch {
            vec![
                skill(1, "first"),
                skill(2, "second"),
                skill(3, "third"),
                END,
            ]
        } else {
            vec![skill(1, "first"), skill(2, "second"), END]
        });
        let desk = if batch {
            desk
        } else {
            desk.answers(vec![skill(1, "third"), END])
        };
        let mut desk = desk
            .answers(vec![text("OK."), END])
            .answers(vec![skill(1, "third"), END])
            .answers(vec![text("Now."), END]);
        desk.kokoro.set_skills(recipes());
        desk.front();
        desk.ask("Read them.");
        let told = results(&desk);
        assert_eq!(told.len(), 3);
        assert!(told[0].contains("Use first carefully."));
        assert!(told[1].contains("Use second carefully."));
        assert!(!told[2].contains("Use third carefully."));
        assert!(matches!(last(&desk).steps[2].state, StepState::Refused(_)));
        desk.ask("Now the third.");
        assert!(results(&desk)[0].contains("Use third carefully."));
    }
}

#[test]
fn no_skills_for_an_empty_catalogue_or_a_model_without_tools() {
    let mut tools = desk()
        .answers(vec![skill(1, "first"), END])
        .answers(vec![text("No."), END]);
    tools.front();
    assert!(!tools.kokoro.skills_enabled());
    assert!(!tools.kokoro.rules().unwrap().contains("skill"));
    tools.ask("Help?");
    assert!(!results(&tools)[0].contains("Use first"));
    assert!(last(&tools).steps.iter().all(|s| !s.is_done()));

    let mut plain = Desk::new().answers(vec![text("Yes."), END]);
    plain.kokoro.set_skills(recipes());
    plain.front();
    assert!(!plain.kokoro.skills_enabled());
    assert!(plain.kokoro.rules().is_none());
    plain.ask("Hello.");
    assert!(
        !plain.fake.asked()[0]
            .turns()
            .any(|(_, t)| t.contains("Help with first."))
    );
}

#[test]
fn an_unknown_recipe_never_loads_other_text_or_spends_a_place() {
    let mut desk = desk()
        .answers(vec![
            skill(1, "unknown"),
            skill(2, "first"),
            skill(3, "second"),
            END,
        ])
        .answers(vec![text("OK."), END]);
    desk.kokoro.set_skills(recipes());
    desk.front();
    desk.ask("Help?");
    assert!(matches!(last(&desk).steps[0].state, StepState::Refused(_)));
    let told = results(&desk);
    assert!(!told[0].contains("carefully"));
    assert!(told[1].contains("Use first carefully."));
    assert!(told[2].contains("Use second carefully."));
    assert!(desk.read.is_empty());
}

#[test]
fn a_recipe_cannot_approve_a_web_request_or_clear_the_private_flag() {
    let mut desk = desk()
        .answers(vec![tools::call("windows"), END])
        .answers(vec![skill(1, "first"), END])
        .answers(vec![online::query("a public query"), END]);
    desk.kokoro.set_skills(recipes());
    desk.fake = desk.fake.web(Ok(WebText {
        text: "Weather.".into(),
        cut: false,
    }));
    desk.front();
    desk.ask("What windows are open?");
    let slip = desk.kokoro.web_slip().unwrap();
    assert!(slip.private.is_some());
    assert!(desk.fake.web_asked().is_empty());
    desk.kokoro.stop();
    assert!(desk.kokoro.web_slip().is_none());
    assert!(desk.fake.web_asked().is_empty());
}

#[test]
fn stopping_or_running_out_of_time_cannot_start_a_recipe() {
    for stop in [false, true] {
        let mut desk = desk();
        desk.kokoro.set_skills(recipes());
        desk.front();
        let q = desk.ask_only("Help?");
        if stop {
            desk.kokoro.stop();
            assert!(q.stop.stopped());
        } else {
            desk.kokoro.no_more_time();
        }
        let mut acts = desk.kokoro.piece(q.ticket, skill(1, "first"));
        acts.extend(desk.kokoro.piece(q.ticket, END));
        for act in acts {
            assert!(!stop);
            let Act::Ask { conversation, .. } = act else {
                panic!("unexpected dispatch")
            };
            assert!(!conversation.entries().any(
                |e| matches!(e, sumi_ai::Entry::Result(_,t) if t.contains("Use first carefully."))
            ));
        }
        assert!(
            !desk
                .kokoro
                .turns()
                .iter()
                .flat_map(|t| &t.steps)
                .any(|s| s.is_done())
        );
    }
}

#[test]
fn the_largest_catalogue_fits_and_the_two_full_recipes_stay_separate() {
    let files = (0..24).map(|i| {
        let name = format!("recipe-{i:02}-{}", "x".repeat(54));
        let summary = "é".repeat(80);
        let body = format!("{i:02}{}", "z".repeat(8190));
        let file = format!("---\nname: {name}\ndescription: {summary}\n---\n{body}");
        (name, file.into_bytes())
    });
    let catalogue = Skills::system(files).unwrap();
    let names = catalogue.iter().map(|(name, _)| name).collect::<Vec<_>>();
    let mut desk = desk()
        .answers(vec![skill(1, names[0]), skill(2, names[23]), END])
        .answers(vec![text("OK."), END]);
    desk.kokoro.set_skills(catalogue);
    desk.front();
    desk.ask("Help?");
    let requests = desk.fake.asked();
    assert_eq!(requests.len(), 2);
    let initial = requests[0].turns().next().unwrap().1;
    assert_eq!(initial.matches("recipe-").count(), 24);
    assert!(!initial.contains("zzz"));
    for (i, step) in [0, 23].into_iter().zip(&last(&desk).steps) {
        assert_eq!(step.state, StepState::Done);
        assert!(step.went.ends_with(&format!("{i:02}{}", "z".repeat(8190))));
    }
    assert_eq!(results(&desk).len(), 2);
}

#[test]
fn new_keeps_the_system_catalogue_but_forgets_the_question_and_web_approval() {
    let mut desk = desk()
        .answers(vec![online::query("public"), END])
        .answers(vec![text("First."), END])
        .answers(vec![skill(1, "first"), END])
        .answers(vec![online::query("another"), END]);
    desk.kokoro.set_skills(recipes());
    desk.fake = desk.fake.web(Ok(WebText {
        text: "Weather.".into(),
        cut: false,
    }));
    desk.front();
    desk.ask("Old question?");
    let ticket = desk.kokoro.web_slip().unwrap().ticket;
    let acts = desk.kokoro.send_to_web(ticket);
    desk.run(acts);
    assert_eq!(desk.fake.web_asked().len(), 1);
    let acts = desk.kokoro.new_conversation();
    desk.run(acts);
    assert!(desk.kokoro.turns().is_empty());
    assert!(desk.kokoro.skills_enabled());
    assert!(desk.kokoro.rules().unwrap().contains("Help with first."));
    desk.ask("Help?");
    assert!(results(&desk)[0].contains("Use first carefully."));
    assert!(desk.kokoro.web_slip().unwrap().private.is_none());
    assert_eq!(desk.fake.web_asked().len(), 1);
}

#[test]
fn a_recipe_cannot_make_a_missing_tool_available() {
    let mut desk = desk()
        .answers(vec![skill(1, "first"), END])
        .answers(vec![online::query("not available"), END])
        .answers(vec![text("No."), END]);
    desk.kokoro.set_skills(recipes());
    desk.front();
    desk.ask("Help?");
    let told = results(&desk);
    assert!(told[0].contains("Use first carefully."));
    assert!(told[1].contains("no tool"));
    assert!(desk.kokoro.web_slip().is_none());
    assert!(desk.fake.web_asked().is_empty());
    assert!(!desk.kokoro.rules().unwrap().contains("WebSearch"));
}
