//! A search can ask for row keys only after a complete read offered them.
use super::*;
use sumi_exchange::semantics::Offer;

fn describe(desk: &Desk, offer: Offer) {
    desk.read(4);
    let [Message::Read(serial, 4, 0)] = desk.asked()[..] else {
        panic!()
    };
    let (mut parts, sent) = snapshot(surface(4), 7, 1).parts_with_offer(offer).unwrap();
    assert_eq!(sent, offer);
    desk.say(Message::ReadPart(serial, parts.remove(0)));
    assert_eq!(desk.told(), ["4 Ok((4, 2))"]);
}

fn lookup(desk: &Desk, window: WindowRow) {
    let log = desk.log.clone();
    desk.reader
        .find_with_keys(&window, question(), move |result| {
            let said =
                result.map(|(answer, keys)| (answer.map(|f| f.matching), keys.as_slice().to_vec()));
            log.borrow_mut().push(format!("{said:?}"));
        });
}

// One key per row of the page, even though all 120 rows travel in the same reply.
fn answer() -> Vec<Vec<u8>> {
    struct Orders(Found);
    impl find::Rows for Orders {
        fn len(&self) -> usize {
            self.0.rows.len()
        }
        fn columns(&self) -> Vec<find::FoundColumn> {
            self.0.columns.clone()
        }
        fn cell(&self, at: usize, column: usize) -> find::Cell {
            self.0.rows[at][column].clone()
        }
    }
    let rows = Orders(found(120));
    let mut engine = find::Engine::new(question(), &rows, &|_| None).unwrap();
    while !engine.step(&rows, 10).unwrap() {}
    let (result, keys) = engine.end_with_keys(|at| Some(4711 + at as u64));
    find::parts_with_keys(&Ok(result), &keys, &question()).unwrap()
}

#[test]
fn the_same_surface_and_query_go_with_each_part_but_keys_only_with_the_page() {
    let desk = Desk::default();
    describe(&desk, Offer::Keyed);
    lookup(&desk, row(4));
    let parts = answer();
    assert!(parts.len() > 2);
    for (i, part) in parts.into_iter().enumerate() {
        assert_eq!(
            desk.asked(),
            [Message::SeekWithKeys(2, surface(4), i as u16, question())]
        );
        assert!(desk.told().is_empty());
        desk.say(Message::SeekPart(2, part));
    }
    assert_eq!(desk.told(), ["Ok((Ok(120), [Some(4711), Some(4712)]))"]);
    desk.point(4, marks([1]));
    assert_eq!(desk.asked(), [Message::Point(3, 4, marks([1]))]);
}

#[test]
fn old_readers_and_old_descriptions_stay_plain() {
    for offer in [Offer::Plain, Offer::Pointing, Offer::Keyed] {
        let desk = Desk::default();
        describe(&desk, Offer::Keyed);
        describe(&desk, offer);
        desk.find(4, question());
        assert_eq!(desk.asked(), [Message::Seek(3, 4, 0, question())]);
        desk.say(Message::SeekPart(3, answer().remove(0)));
        assert_eq!(desk.told(), ["find Err(Bad)"]);
        lookup(&desk, row(4));
        let expected = if offer == Offer::Keyed {
            Message::SeekWithKeys(4, surface(4), 0, question())
        } else {
            Message::Seek(4, 4, 0, question())
        };
        assert_eq!(desk.asked(), [expected]);
        desk.say(Message::SeekPart(
            4,
            find::parts(&Ok(found(1))).unwrap().remove(0),
        ));
        assert_eq!(desk.told(), ["Ok((Ok(1), []))"]);
    }
}

#[test]
fn an_unavailable_search_leaves_existing_marks_navigable() {
    for offer in [Offer::Pointing, Offer::Keyed] {
        let desk = Desk::default();
        describe(&desk, offer);
        desk.point(4, marks([2]));
        assert_eq!(desk.asked(), [Message::Point(2, 4, marks([2]))]);
        desk.say(Message::Pointed(2, vec![2]));
        assert_eq!(desk.told(), ["point Ok([2])"]);
        lookup(&desk, row(4));
        let expected = if offer == Offer::Keyed {
            Message::SeekWithKeys(3, surface(4), 0, question())
        } else {
            Message::Seek(3, 4, 0, question())
        };
        assert_eq!(desk.asked(), [expected]);
        desk.say(Message::ReadFailed(3, ReadError::NotDescribed));
        assert_eq!(desk.told(), ["Err(NotDescribed)"]);
        lookup(&desk, row(4));
        desk.light(4, 2, false);
        assert_eq!(desk.asked(), [Message::Light(4, 2, false)]);
        desk.light(4, 2, true);
        assert_eq!(desk.asked(), [Message::Light(4, 2, true)]);
        assert_eq!(desk.told(), ["Err(NotDescribed)"]);
    }
}

#[test]
fn an_unread_or_replaced_window_is_not_searched_by_number() {
    let desk = Desk::default();
    lookup(&desk, row(4));
    assert!(desk.asked().is_empty());
    assert_eq!(desk.told(), ["Err(NotDescribed)"]);
    describe(&desk, Offer::Keyed);
    let new = WindowRow {
        generation: 200,
        ..row(4)
    };
    lookup(&desk, new.clone());
    assert!(desk.asked().is_empty());
    assert_eq!(desk.told(), ["Err(NotDescribed)"]);
    desk.windows("open");
    lookup(&desk, row(4));
    assert_eq!(desk.asked(), [Message::Windows(4)]);
    desk.say(Message::WindowRows(4, vec![new]));
    assert!(desk.asked().is_empty());
    assert_eq!(desk.told(), ["open Ok([\"Order 4\"])", "Err(NotDescribed)"]);
}

#[test]
fn a_failed_reread_or_session_change_retires_search_support() {
    let desk = Desk::default();
    describe(&desk, Offer::Keyed);
    desk.read(4);
    lookup(&desk, row(4));
    assert_eq!(desk.asked(), [Message::Read(2, 4, 0)]);
    let (p, _) = snapshot(surface(4), 9, 100)
        .parts_with_offer(Offer::Keyed)
        .unwrap();
    desk.say(Message::ReadPart(2, p[0].clone()));
    assert_eq!(desk.asked(), [Message::Read(2, 4, 1)]);
    desk.say(Message::ReadFailed(2, ReadError::NotNow));
    assert!(desk.asked().is_empty());
    assert_eq!(desk.told(), ["4 Err(NotNow)", "Err(NotDescribed)"]);
    // The old pointing offer survives the temporary refusal. A new search does not.
    desk.light(4, 1, false);
    assert_eq!(desk.asked(), [Message::Light(4, 1, false)]);

    describe(&desk, Offer::Keyed);
    lookup(&desk, row(4));
    assert_eq!(
        desk.asked(),
        [Message::SeekWithKeys(6, surface(4), 0, question())]
    );
    desk.reader
        .receive(Message::SeekPart(6, answer().remove(0)));
    desk.turn_on(SESSION + 1);
    assert!(desk.asked.take().is_empty());
    assert_eq!(desk.told(), ["Err(NoAnswer)"]);
    lookup(&desk, row(4));
    assert!(desk.asked().is_empty());
    assert_eq!(desk.told(), ["Err(NotDescribed)"]);
}

#[test]
fn a_reread_that_never_entered_the_queue_leaves_the_offer_alone() {
    let desk = Desk::default();
    describe(&desk, Offer::Keyed);
    for window in 10..18 {
        desk.read(window);
    }
    desk.read(4);
    desk.run();
    assert_eq!(desk.told(), ["4 Err(Busy)"]);
    for serial in 2..10 {
        assert_eq!(desk.asked(), [Message::Read(serial, serial + 8, 0)]);
        desk.say(Message::ReadFailed(serial, ReadError::Gone));
    }
    lookup(&desk, row(4));
    assert_eq!(
        desk.asked(),
        [Message::SeekWithKeys(10, surface(4), 0, question())]
    );
}

#[test]
fn a_mixed_reply_ends_the_search_without_a_plain_retry() {
    let desk = Desk::default();
    describe(&desk, Offer::Keyed);
    lookup(&desk, row(4));
    assert_eq!(
        desk.asked(),
        [Message::SeekWithKeys(2, surface(4), 0, question())]
    );
    desk.say(Message::SeekPart(2, answer().remove(0)));
    assert_eq!(
        desk.asked(),
        [Message::SeekWithKeys(2, surface(4), 1, question())]
    );
    desk.say(Message::SeekPart(
        2,
        find::parts(&Ok(found(120))).unwrap().remove(1),
    ));
    assert_eq!(desk.told(), ["Err(Bad)"]);
    assert!(desk.asked().is_empty());
}
