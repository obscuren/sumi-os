//! A question's own time, from Enter until all calls have been answered.

use super::window::Rig;
use super::*;
use crate::{Clock, clock};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, UNIX_EPOCH};

const WINTER: u64 = 1_798_319_760;
const SUMMER: u64 = 1_782_858_600;
const LINE: &str = "Sumi: It is Saturday 26 December 2026, 22:16, CET.";

fn at(seconds: u64) -> Option<Clock> {
    let rule = sumi_tz::Rule::parse("CET-1CEST,M3.5.0,M10.5.0/3").unwrap();
    clock(UNIX_EPOCH + Duration::from_secs(seconds), &rule)
}

#[test]
fn summer_and_winter_have_their_names() {
    assert_eq!(at(WINTER).unwrap().zone, "CET");
    // In UTC it is still the day before.
    let july = at(SUMMER).unwrap();
    assert_eq!(july.zone, "CEST");
    assert_eq!(
        (july.month, july.day, july.hour, july.minute),
        (7, 1, 0, 30)
    );
    assert!(at(1_767_225_599).is_none());
    assert!(at(1_767_225_600).is_some());
}

#[test]
fn the_date_goes_with_the_question() {
    let mut rig = Rig::new(Desk::new().answers(vec![text("Saturday."), END]));
    let when = Rc::new(Cell::new(WINTER));
    let given = when.clone();
    rig.window = rig.window.with_clock(move || at(given.get()));
    rig.opens();
    rig.types("What day is it?");
    rig.key(kami::keys::RETURN);
    // The second look has not finished yet.
    when.set(SUMMER);
    rig.run();
    let turns = rig.desk.last();
    assert!(turns[1].1.contains("Print Shop"));
    assert!(turns[1].1.ends_with(&format!(
        "End of this part CODE.\n{LINE}\nFrom the user CODE:\nWhat day is it?"
    )));
    assert_eq!(turns[0].1, RULES.text());
}

#[test]
fn it_is_the_same_in_all_requests_of_a_question() {
    let desk = tools::desk()
        .answers(vec![tools::call("windows"), END])
        .answers(vec![text("Five."), END])
        .answers(vec![text("Wednesday."), END]);
    let mut rig = Rig::new(desk);
    let reads = Rc::new(Cell::new(0));
    let source = reads.clone();
    rig.window = rig.window.with_clock(move || {
        source.set(source.get() + 1);
        at(if source.get() == 1 { WINTER } else { SUMMER })
    });
    rig.opens();
    assert_eq!(reads.get(), 0);
    rig.ask("How many windows?");
    assert_eq!(reads.get(), 1);
    rig.ask("What day is it?");
    assert_eq!(reads.get(), 2);
    let sent = rig.desk.fake.asked();
    assert_eq!(sent.len(), 3);
    for request in &sent[..2] {
        let mut turns = request.turns();
        let (_, rules) = turns.next().unwrap();
        assert!(!rules.contains("2026"));
        let (_, user) = turns.next().unwrap();
        assert_eq!(
            user,
            format!("{LINE}\nFrom the user K7QD:\nHow many windows?")
        );
    }
    let turns = sent[2].turns().collect::<Vec<_>>();
    assert_eq!(turns[1].1, "From the user K7QD:\nHow many windows?");
    assert_eq!(
        turns[3].1,
        "Sumi: It is Wednesday 1 July 2026, 00:30, CEST.\nFrom the user K7QD:\nWhat day is it?"
    );
}

#[test]
fn without_a_clock_no_line() {
    let mut rig = Rig::new(Desk::new().answers(vec![text("Hello."), END]));
    rig.window = rig.window.with_clock(|| at(0));
    rig.opens();
    rig.ask("Hello?");
    assert!(!rig.desk.last()[1].1.contains("Sumi: It is "));
}

#[test]
fn a_zone_cannot_reveal_the_code() {
    // The test source can only give K7QD. Even a valid abbreviation can contain it.
    let rule = sumi_tz::Rule::parse("<K7QD>0").unwrap();
    let mut rig = Rig::new(Desk::new());
    rig.window = rig
        .window
        .with_clock(move || clock(UNIX_EPOCH + Duration::from_secs(WINTER), &rule));
    rig.opens();
    rig.ask("Hello?");
    assert_eq!(rig.desk.asked(), 0);
    assert!(rig.sees("The computer gave no random number."));
}
