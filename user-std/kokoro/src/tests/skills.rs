//! Only the reviewed summaries go in advance. A request can read two recipes per question.
use super::tools::{desk, last, results};
use super::*;
use crate::work::{What, Work};
use crate::{Job, StepState};
use sumi_ai::{Call, PersonalSkill, Skills, WebText};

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

const PERSONAL: &str = "---\nname: notes\ndescription: Help with CODE.\n---\nUse CODE and é.\n";

pub(super) fn notes() -> PersonalSkill {
    PersonalSkill::new("notes", PERSONAL.as_bytes().to_vec()).unwrap()
}

/// Run the actual dispatch loop with a synthetic broker and model.
fn dispatch(
    desk: &mut Desk,
    q: Question,
    read: impl FnMut(&str, &Stop) -> Option<Vec<u8>>,
) -> Vec<Act> {
    let ticket = q.ticket;
    let job = Job {
        ticket,
        work: Work::Ask {
            to: q.to,
            conversation: q.conversation,
            personal: desk.kokoro.skills().personal().cloned().collect(),
            stop: q.stop,
            goes_on: desk.kokoro.goes_on(),
        },
    };
    let mut acts = Vec::new();
    job.run_with_reader(&desk.fake, None, read, |heard| {
        match heard.0 {
            What::Taken => desk.kokoro.taken(ticket),
            What::Piece(piece) => acts.extend(desk.kokoro.piece(ticket, piece)),
            What::Expired(name) => acts.extend(desk.kokoro.expired(ticket, &name)),
            _ => panic!("unexpected reply"),
        }
        true
    });
    acts
}

#[test]
fn each_approved_file_must_still_match_before_the_first_request() {
    for changed in [
        None,
        Some(PERSONAL.replace("Help", "Send")),
        Some(PERSONAL.replace("Use", "Hide")),
        Some(PERSONAL.trim_end().into()),
    ] {
        let mut desk = desk();
        desk.kokoro.set_skills(recipes());
        desk.front();
        let other = PERSONAL.replace("notes", "another");
        let skill = PersonalSkill::new("another", other.as_bytes().to_vec()).unwrap();
        assert!(desk.kokoro.enable_personal(notes()));
        assert!(desk.kokoro.enable_personal(skill));
        let draft = " A\u{202e} question. ";
        let q = desk.ask_only(draft);
        let mut checked = Vec::new();
        let acts = dispatch(&mut desk, q, |name, _| {
            checked.push(name.to_string());
            match name {
                "another" => Some(other.as_bytes().to_vec()),
                "notes" => changed.as_ref().map(|text| text.as_bytes().to_vec()),
                _ => panic!("only approved personal names should be checked"),
            }
        });
        assert_eq!(checked, ["another", "notes"]);
        assert!(acts.is_empty() && desk.fake.asked().is_empty());
        assert!(desk.kokoro.turns().is_empty());
        assert_eq!(desk.kokoro.words(), draft);
        assert_eq!(desk.kokoro.doing(), Doing::Nothing);
        let notice = desk.kokoro.notice();
        assert!(notice.contains("A personal skill was turned off."));
        for secret in ["notes", "CODE", "another", "question", "/"] {
            assert!(!notice.contains(secret));
        }
        let skills = desk.kokoro.skills();
        assert!(skills.is_personal("another"));
        assert!(!skills.is_personal("notes"));
        assert!(skills.get("first").is_some());
        assert!(!desk.kokoro.rules().unwrap().contains("- notes:"));
    }
}

#[test]
fn changes_stop_a_continuation_even_between_busy_attempts() {
    for busy in [false, true] {
        let mut desk = desk()
            .answers(vec![skill(1, "notes"), END])
            .answers(vec![Err(Error::Busy)])
            .answers(vec![text("Should not be used."), END]);
        desk.front();
        assert!(desk.kokoro.enable_personal(notes()));
        let q = desk.ask_only("Please help.");
        let acts = dispatch(&mut desk, q, |_, _| Some(PERSONAL.as_bytes().to_vec()));
        let Act::Ask {
            ticket,
            to,
            conversation,
            stop,
        } = acts.into_iter().next().unwrap()
        else {
            panic!("expected a continuation")
        };
        assert!(desk.kokoro.goes_on());
        let draft = if busy { "Next draft." } else { "   " };
        desk.kokoro.typed(draft);
        let q = Question {
            ticket,
            to,
            conversation,
            stop: stop.clone(),
        };
        let mut checks = 0;
        let acts = dispatch(&mut desk, q, |_, _| {
            checks += 1;
            if busy && checks == 1 {
                Some(PERSONAL.as_bytes().to_vec())
            } else {
                Some(PERSONAL.replace("Use", "Replacement").into_bytes())
            }
        });
        assert_eq!(checks, if busy { 2 } else { 1 });
        assert!(acts.is_empty() && stop.stopped());
        let requests = desk.fake.asked();
        assert_eq!(requests.len(), checks);
        assert!(
            !requests
                .iter()
                .flat_map(Conversation::entries)
                .any(|entry| {
                    matches!(entry, sumi_ai::Entry::Result(_, text) if text.contains("Replacement"))
                })
        );
        assert!(!desk.kokoro.skills().is_personal("notes"));
        assert!(!desk.kokoro.rules().unwrap().contains("skill"));
        assert_eq!(desk.kokoro.words(), draft);
        desk.kokoro.taken(ticket);
        assert!(desk.kokoro.piece(ticket, text("late")).is_empty());
        assert!(!last(&desk).steps[0].taken);
        assert!(!last(&desk).goes);
        assert!(desk.kokoro.answer().is_empty());
        assert!(desk.kokoro.enter().is_empty());
        assert!(desk.kokoro.notice().contains("New conversation"));
    }
}

#[test]
fn a_revoked_recipe_cannot_travel_in_an_earlier_answer() {
    let mut desk = desk()
        .answers(vec![text("Earlier private answer."), END])
        .answers(vec![text("New answer."), END]);
    desk.front();
    assert!(desk.kokoro.enable_personal(notes()));
    let q = desk.ask_only("Help?");
    assert!(dispatch(&mut desk, q, |_, _| Some(PERSONAL.as_bytes().to_vec())).is_empty());
    let q = desk.ask_only("Again?");
    assert!(dispatch(&mut desk, q, |_, _| None).is_empty());
    assert_eq!(desk.kokoro.answer(), "Earlier private answer.");
    assert!(!last(&desk).goes);
    assert!(desk.kokoro.enter().is_empty());
    desk.front();
    assert!(desk.kokoro.enter().is_empty());
    assert_eq!(desk.fake.asked().len(), 1);
    let acts = desk.kokoro.new_conversation();
    desk.run(acts);
    assert_eq!(desk.kokoro.words(), "Again?");
    desk.enter();
    assert_eq!(desk.kokoro.answer(), "New answer.");
    assert!(desk.fake.asked()[1].turns().all(|(_, part)| {
        !part.contains("Earlier private") && !part.contains("Help with CODE.")
    }));
}

#[test]
fn cancellation_and_late_checks_cannot_revoke_a_fresh_approval() {
    let mut desk = desk();
    desk.front();
    assert!(desk.kokoro.enable_personal(notes()));
    let old = desk.ask_only("Wait.");
    let old_ticket = old.ticket;
    assert!(
        dispatch(&mut desk, old, |_, stop| {
            stop.stop();
            None
        })
        .is_empty()
    );
    assert!(desk.fake.asked().is_empty());
    assert!(desk.kokoro.disable_personal("notes"));
    assert!(desk.kokoro.enable_personal(notes()));
    let q = desk.ask_only("Help?");
    desk.kokoro.expired(old_ticket, "notes");
    desk.kokoro.expired(q.ticket, "wrong");
    assert!(!q.stop.stopped());
    desk.kokoro.taken(q.ticket);
    desk.kokoro.expired(q.ticket, "notes");
    assert!(desk.kokoro.skills().is_personal("notes"));
    let acts = desk.kokoro.new_conversation();
    desk.run(acts);
    assert!(q.stop.stopped());
    desk.kokoro.expired(q.ticket, "notes");
    assert!(desk.kokoro.skills().is_personal("notes"));
    assert!(desk.kokoro.notice().is_empty());
    // The setter at startup cannot import approvals from another instance.
    let mut other = Kokoro::default();
    other.set_skills(desk.kokoro.skills().clone());
    assert!(other.skills().personal().next().is_none());
}

#[test]
fn a_personal_recipe_is_separate_in_the_preview_request_and_step() {
    let mut desk = desk()
        .answers(vec![skill(1, "notes"), skill(2, "first"), END])
        .answers(vec![skill(1, "second"), END])
        .answers(vec![text("OK."), END]);
    desk.kokoro.set_skills(recipes());
    desk.front();
    let system = desk.kokoro.rules().unwrap();
    assert!(desk.kokoro.enable_personal(notes()));
    assert!(!desk.kokoro.enable_personal(notes()));
    let shown = desk.kokoro.rules().unwrap();
    assert_eq!(
        &*shown,
        format!("{system}\n\nAvailable personal skills:\n- notes: Help with CODE.")
    );
    desk.ask("Help?");
    let requests = desk.fake.asked();
    assert_eq!(requests.len(), 3);
    for request in &requests {
        let rules = request.turns().next().unwrap().1;
        assert_eq!(rules.replace("K7QD", "CODE"), &*shown);
        assert!(rules.contains("Help with CODE."));
        assert!(!rules.contains("Use CODE"));
        assert!(!format!("{request:?}").contains("Help with CODE."));
    }
    let told = results(&desk);
    assert_eq!(told[0], "Personal skill notes:\nUse CODE and é.\n");
    assert_eq!(told[1], "Sumi skill first:\nUse first carefully.\n");
    assert!(told[2].contains("Only two skills"));
    let steps = &last(&desk).steps;
    assert_eq!(steps[0].says, "Read the personal skill “notes”");
    assert!(steps[0].private_recipe && !steps[1].private_recipe);
    assert_eq!(&*steps[0].went, told[0]);
    assert!(steps[0].taken);
    assert!(matches!(steps[2].state, StepState::Refused(_)));
    assert!(desk.read.is_empty() && desk.kokoro.save().is_none());
    assert!(!desk.kokoro.disable_personal("first"));
    assert!(desk.kokoro.disable_personal("notes"));
    assert_eq!(desk.kokoro.rules().unwrap(), system);
    assert!(last(&desk).steps[0].private_recipe);
}

#[test]
fn an_approved_recipe_can_never_add_a_tool_or_skip_a_refusal() {
    let mut desk = desk()
        .answers(vec![skill(1, "notes"), END])
        .answers(vec![online::query("details"), END])
        .answers(vec![tools::call("work"), END])
        .answers(vec![text("No."), END]);
    desk.front();
    assert!(desk.kokoro.enable_personal(notes()));
    desk.ask("Help?");
    let told = results(&desk);
    assert_eq!(told.len(), 3);
    assert!(told[1..].iter().all(|text| text.contains("no tool")));
    assert!(desk.kokoro.web_slip().is_none());
    assert!(desk.fake.web_asked().is_empty());
}

#[test]
fn the_code_must_be_absent_from_the_personal_description_and_steps() {
    for part in ["Help with", "Use"] {
        let file = PERSONAL.replace(part, "k-7-Q-d");
        let mut desk = desk();
        desk.front();
        let skill = PersonalSkill::new("notes", file.into_bytes()).unwrap();
        assert!(desk.kokoro.enable_personal(skill));
        desk.ask("Help?");
        assert_eq!(desk.asked(), 0);
        assert_eq!(desk.kokoro.words(), "Help?");
        assert!(desk.kokoro.notice().contains("Nothing was sent."));
    }
}

#[test]
fn no_personal_approval_for_a_plain_model_or_an_existing_conversation() {
    let mut plain = Desk::opened();
    assert!(!plain.kokoro.enable_personal(notes()));
    let mut desk = desk().answers(vec![text("Done."), END]);
    desk.front();
    desk.ask("Help?");
    assert!(!desk.kokoro.enable_personal(notes()));
    let acts = desk.kokoro.new_conversation();
    desk.run(acts);
    assert!(desk.kokoro.enable_personal(notes()));
    desk.models = Ok(listing(mac()));
    desk.front();
    assert!(!desk.kokoro.can_use_skills());
    assert!(desk.kokoro.rules().is_none());
    let q = desk.ask_only("Hello.");
    assert!(
        q.conversation
            .turns()
            .all(|(_, part)| !part.contains("Help with CODE."))
    );
    desk.kokoro.expired(q.ticket, "notes");
    assert!(!desk.kokoro.skills().is_personal("notes"));
    assert_eq!(desk.kokoro.words(), "Hello.");
}

#[test]
fn the_catalogue_and_one_requested_recipe_go_at_different_steps() {
    let mut desk = desk()
        .answers(vec![skill(1, "first"), END])
        .answers(vec![text("Done."), END])
        .answers(vec![text("Yes."), END]);
    desk.kokoro.set_skills(recipes());
    desk.front();
    assert!(desk.kokoro.can_use_skills() && !desk.kokoro.skills().is_empty());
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
    assert!(tools.kokoro.can_use_skills());
    assert!(tools.kokoro.skills().is_empty());
    assert!(!tools.kokoro.rules().unwrap().contains("skill"));
    tools.ask("Help?");
    assert!(!results(&tools)[0].contains("Use first"));
    assert!(last(&tools).steps.iter().all(|s| !s.is_done()));

    let mut plain = Desk::new().answers(vec![text("Yes."), END]);
    plain.kokoro.set_skills(recipes());
    plain.front();
    assert!(!plain.kokoro.can_use_skills());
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
    assert!(desk.kokoro.can_use_skills() && !desk.kokoro.skills().is_empty());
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
