//! This process uses a different assistant name for its whole run.
use sumi_ai::{Piece, Role, fake::Fake, set_assistant_name};
use tools::ask::{Monotonic, Options, run};

#[test]
fn the_model_gets_the_name_and_the_terminal_gets_a_notice() {
    assert!(set_assistant_name("K7QD CODE"));
    let fake = Fake::new().answers(vec![
        Ok(Piece::Text("Done".into())),
        Ok(Piece::End { cut_short: false }),
    ]);
    let options = Options {
        model: None,
        list: false,
        go_on: false,
        words: "Read this".into(),
    };
    let (mut out, mut said) = (Vec::new(), Vec::new());
    let mut pipe = &b"one"[..];
    assert_eq!(
        run(
            &options,
            &fake,
            None,
            Some(&mut pipe),
            &mut out,
            &mut said,
            None::<&Monotonic>,
        ),
        0
    );
    let asked = fake.asked();
    let mut turns = asked[0].turns();
    let (role, first) = turns.next().unwrap();
    assert_eq!(role, Role::System);
    assert!(first.starts_with("You are K7QD CODE, the assistant of Sumi"));
    assert!(first.contains("You have no tools here."));
    assert!(first.contains("Only `ask -c` goes on"));
    assert!(turns.next().unwrap().1.starts_with("From outside "));
    assert!(turns.next().is_none());
    let said = String::from_utf8(said).unwrap();
    assert!(said.contains("your assistant’s name"));
    assert!(!said.contains("K7QD"));
    assert_eq!(out, b"Done\n");
}
