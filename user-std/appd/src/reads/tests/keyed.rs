//! Neither a declaration nor an answer to a search gives a reader the right to ask for keys.
use super::pointing::{describe, send};
use super::*;
use sumi_exchange::wire::Message::{
    Describe, Described, Find, FindWithKeys, Read, ReadFailed, ReadPart, Seek, SeekPart,
    SeekWithKeys,
};

fn shop_surface() -> Surface {
    Surface {
        generation: 43,
        ..surface(WINDOW)
    }
}

fn seek(part: u16) -> Message {
    SeekWithKeys(7, shop_surface(), part, query(true))
}

fn ready(m: &Machine) -> Reads {
    let mut r = Reads::default();
    r.finds(SHOP);
    let last = describe(&mut r, m, 1, Offer::Keyed);
    let sent = send(&mut r, Some(last), true);
    let [(KOKORO, ReadPart(3, bytes))] = sent.as_slice() else {
        panic!()
    };
    let (_, offer) = Assembler::new(shop_surface())
        .push_with_offer(bytes)
        .unwrap()
        .unwrap();
    assert_eq!(offer, Offer::Keyed);
    r
}

fn start(r: &mut Reads, m: &Machine) -> u64 {
    let request = asks(r, seek(0), m);
    let (SHOP, FindWithKeys(id, ..)) = request else {
        panic!("{request:?}")
    };
    assert_eq!(
        send(r, Some(request), true),
        [(SHOP, FindWithKeys(id, shop_surface(), 0, query(true)))]
    );
    id
}

/// A kept answer in several parts. The five rows of the page have keys.
fn keyed() -> Vec<Vec<u8>> {
    struct Orders(find::Found);
    impl find::Rows for Orders {
        fn len(&self) -> usize {
            self.0.rows.len()
        }
        fn columns(&self) -> Vec<FoundColumn> {
            self.0.columns.clone()
        }
        fn cell(&self, at: usize, column: usize) -> Shown {
            self.0.rows[at][column].clone()
        }
    }
    let rows = Orders(found(300, 500, true));
    let q = query(true);
    let mut engine = find::Engine::new(q.clone(), &rows, &|_| Some(0)).unwrap();
    while !engine.step(&rows, 300).unwrap() {}
    let (answer, keys) = engine.end_with_keys(|i| Some(1000 + i as u64));
    let parts = find::parts_with_keys(&Ok(answer), &keys, &q).unwrap();
    assert!(parts.len() > 1 && parts.iter().all(|p| p.starts_with(b"SFA2")));
    parts
}

/// Nothing goes to the reader before the last part.
fn reply(r: &mut Reads, m: &Machine, id: u64, parts: &[Vec<u8>]) -> Told {
    for (i, bytes) in parts.iter().enumerate() {
        let told = r
            .message(SHOP, None, false, &Message::Found(id, bytes.clone()), m)
            .unwrap();
        if i + 1 == parts.len() {
            return told;
        }
        assert_eq!(
            send(r, Some(told), true),
            [(
                SHOP,
                FindWithKeys(id, shop_surface(), i as u16 + 1, query(true))
            )]
        );
    }
    panic!("missing answer")
}

#[test]
fn only_the_delivered_offer_to_this_reader_enables_keys() {
    for ok in [false, true] {
        let m = Machine::new();
        let mut r = Reads::default();
        r.finds(SHOP);
        r.describes(SHOP);
        assert_eq!(asks(&mut r, seek(0), &m), no(7, ReadError::Denied));
        let first = describe(&mut r, &m, 300, Offer::Keyed);
        send(&mut r, Some(first), true);
        let mut part = 1;
        while r.read.is_some() {
            let told = asks(&mut r, Read(3, WINDOW, part), &m);
            assert!(matches!(told, (KOKORO, ReadPart(3, _))));
            assert!(!r.was_read(KOKORO, WINDOW, 43));
            let last = r.read.is_none();
            send(&mut r, Some(told), !last || ok);
            part += 1;
        }
        assert!(part > 1);
        if ok {
            start(&mut r, &m);
        } else {
            assert_eq!(asks(&mut r, seek(0), &m), no(7, ReadError::Denied));
        }
    }
}

#[test]
fn a_partial_reread_retires_keys_but_preserves_pointing() {
    let m = Machine::new();
    for interrupted in [true, false] {
        let mut r = ready(&m);
        let first = describe(&mut r, &m, if interrupted { 300 } else { 1 }, Offer::Keyed);
        // Either stop after receiving the first part, or lose the single, final part.
        send(&mut r, Some(first), interrupted);
        assert_eq!(asks(&mut r, seek(0), &m), no(7, ReadError::NotDescribed));
        assert!(r.read.is_none());
        assert!(matches!(
            asks(&mut r, Message::Point(8, WINDOW, vec![]), &m),
            (SHOP, Message::Point(_, WINDOW, _))
        ));
    }
}

#[test]
fn ordinary_searches_stay_plain_and_do_not_negotiate() {
    let m = Machine::new();
    let mut r = ready(&m);
    for offer in [Offer::Keyed, Offer::Pointing, Offer::Plain] {
        let last = describe(&mut r, &m, 1, offer);
        send(&mut r, Some(last), true);
        let ordinary = Seek(7, WINDOW, 0, query(false));
        let (SHOP, Find(id, WINDOW, 0, q)) = asks(&mut r, ordinary, &m) else {
            panic!()
        };
        assert_eq!(q, query(false));
        let reply = r.message(SHOP, None, false, &Message::Found(id, few()), &m);
        assert_eq!(send(&mut r, reply, true), [(KOKORO, SeekPart(7, few()))]);
        if offer == Offer::Keyed {
            start(&mut r, &m);
        } else {
            assert_eq!(asks(&mut r, seek(0), &m), no(7, ReadError::NotDescribed));
        }
    }
}

#[test]
fn both_rights_are_checked_before_a_keyed_request() {
    let m = Machine::new();
    let mut r = ready(&m);
    let read_only = SystemApp {
        rights: crate::system::Rights {
            points: false,
            ..kokoro().unwrap().rights
        },
        ..*kokoro().unwrap()
    };
    m.asked();
    for part in [0, 1] {
        for app in [None, Some(&read_only)] {
            assert_eq!(
                r.message(KOKORO, app, false, &seek(part), &m),
                Some(no(7, ReadError::Denied))
            );
        }
        assert_eq!(
            r.message(KOKORO, kokoro(), true, &seek(part), &m),
            Some(no(7, ReadError::NotNow))
        );
    }
    assert!(m.asked().is_empty());
    // A description for a reader without points must drop both offers.
    let (_, Describe(id, ..)) = r
        .message(KOKORO, Some(&read_only), false, &Read(2, WINDOW, 0), &m)
        .unwrap()
    else {
        panic!()
    };
    let s = snapshot(shop_surface(), 1, 1);
    let bytes = s.parts_with_offer(Offer::Keyed).unwrap().0.remove(0);
    let told = r.message(SHOP, None, false, &Described(id, bytes), &m);
    assert_eq!(
        send(&mut r, told, true),
        [(KOKORO, ReadPart(2, s.parts().unwrap().remove(0)))]
    );
    assert_eq!(asks(&mut r, seek(0), &m), no(7, ReadError::NotDescribed));
}

#[test]
fn keyed_search_requires_the_exact_live_reader_owner_and_surface() {
    let mut m = Machine::new();
    let mut r = ready(&m);
    let s = shop_surface();
    for stale in [
        Surface {
            generation: 44,
            ..s
        },
        Surface { session: 8, ..s },
        Surface {
            window: 43,
            generation: 41,
            ..s
        },
    ] {
        assert_eq!(
            asks(&mut r, SeekWithKeys(7, stale, 0, query(true)), &m),
            no(7, ReadError::Denied)
        );
    }
    m.front = EDIT;
    assert_eq!(
        r.message(EDIT, kokoro(), false, &seek(0), &m),
        Some((EDIT, ReadFailed(7, ReadError::Denied)))
    );
    assert_eq!(asks(&mut r, seek(0), &m), no(7, ReadError::NotNow));
    m.front = KOKORO;
    m.locked = true;
    assert_eq!(asks(&mut r, seek(0), &m), no(7, ReadError::NotNow));
    m.locked = false;
    assert_eq!(r.starts.len(), 1);
    // A changed owner cannot inherit the agreement even with the same window and generation.
    m.apps[1].0 = peer(8);
    r.finds(peer(8));
    assert_eq!(asks(&mut r, seek(0), &m), no(7, ReadError::Gone));
    assert!(!r.was_read(KOKORO, WINDOW, 43));
    let mut r = Reads::default();
    let m = Machine::new();
    let last = describe(&mut r, &m, 1, Offer::Keyed);
    send(&mut r, Some(last), true);
    // Finds is still required.
    assert_eq!(asks(&mut r, seek(0), &m), no(7, ReadError::NotDescribed));
}

#[test]
fn the_broker_rewrites_the_whole_answer_in_either_format() {
    let m = Machine::new();
    let mut r = ready(&m);
    for parts in [
        keyed(),
        many(),
        find::parts(&Err(Refused::NoColumn(12))).unwrap(),
    ] {
        let id = start(&mut r, &m);
        let mut sent = parts.clone();
        // Split a part differently. A byte relay would preserve this extra header.
        let mut last = sent.last_mut().unwrap()[..8].to_vec();
        last.push(sent.last_mut().unwrap().pop().unwrap());
        last[4..6].copy_from_slice(&(sent.len() as u16).to_le_bytes());
        sent.push(last);
        let count = sent.len() as u16;
        for p in &mut sent {
            p[6..8].copy_from_slice(&count.to_le_bytes());
        }
        let mut next = reply(&mut r, &m, id, &sent);
        for (i, bytes) in parts.iter().enumerate() {
            assert_eq!(
                send(&mut r, Some(next.clone()), true),
                [(KOKORO, SeekPart(7, bytes.clone()))]
            );
            if i + 1 < parts.len() {
                next = asks(&mut r, seek(i as u16 + 1), &m);
            }
        }
        assert!(r.read.is_none() && r.owe.is_empty());
    }
}

#[test]
fn keyed_parts_cannot_change_kind_query_identity_or_order() {
    let m = Machine::new();
    let mut r = ready(&m);
    let parts = keyed();
    let s = shop_surface();
    for wrong in [
        Read(7, WINDOW, 1),
        Seek(7, WINDOW, 1, query(true)),
        SeekWithKeys(7, s, 1, query(false)),
        SeekWithKeys(
            7,
            Surface {
                generation: 44,
                ..s
            },
            1,
            query(true),
        ),
        SeekWithKeys(7, Surface { session: 8, ..s }, 1, query(true)),
        SeekWithKeys(8, s, 1, query(true)),
        seek(2),
    ] {
        let id = start(&mut r, &m);
        let first = reply(&mut r, &m, id, &parts);
        assert!(matches!(
            send(&mut r, Some(first), true).as_slice(),
            [(KOKORO, SeekPart(7, _))]
        ));
        assert!(matches!(
            asks(&mut r, wrong, &m),
            (KOKORO, ReadFailed(_, ReadError::NoAnswer))
        ));
        assert_eq!(asks(&mut r, seek(1), &m), no(7, ReadError::NoAnswer));
    }
}

#[test]
fn the_offer_cannot_arrive_after_its_deadline() {
    for offer in [Offer::Pointing, Offer::Keyed] {
        let m = Machine::new();
        let mut r = Reads::default();
        r.describes(SHOP);
        r.finds(SHOP);
        let (SHOP, Describe(id, ..)) = asks(&mut r, Read(3, WINDOW, 0), &m) else {
            panic!()
        };
        let single = snapshot(shop_surface(), 1, 1)
            .parts_with_offer(offer)
            .unwrap()
            .0;
        assert_eq!(single.len(), 1);
        let until = r.deadline();
        let told = r.answered(SHOP, (id, &single[0], false), until - 1, |_, _| Ok(until));
        assert_eq!(send(&mut r, told, true), [no(3, ReadError::NoAnswer)]);
        assert!(!r.was_read(KOKORO, WINDOW, 43));

        let first = describe(&mut r, &m, 300, offer);
        send(&mut r, Some(first), true);
        let until = r.deadline();
        let mut part = 1;
        loop {
            let Step::Checked { parts, .. } = &r.read.as_ref().unwrap().step else {
                panic!()
            };
            if parts.len() == 1 {
                break;
            }
            let next = asks(&mut r, Read(3, WINDOW, part), &m);
            send(&mut r, Some(next), true);
            part += 1;
        }
        let last = r.part(
            KOKORO,
            (3, WINDOW, part),
            Request::Description { points: true },
            until - 1,
            |_, _| Ok(until),
        );
        assert_eq!(send(&mut r, Some(last), true), [no(3, ReadError::NoAnswer)]);
        assert!(r.read.is_none() && !r.was_read(KOKORO, WINDOW, 43));
        assert_eq!(asks(&mut r, seek(0), &m), no(7, ReadError::Denied));
    }
}

#[test]
fn checking_the_first_part_consumes_fetch_time_for_offers_and_keyed_results() {
    let m = Machine::new();
    for search in [false, true] {
        let mut r = ready(&m);
        let (id, parts) = if search {
            (start(&mut r, &m), keyed())
        } else {
            let (SHOP, Describe(id, ..)) = asks(&mut r, Read(3, WINDOW, 0), &m) else {
                panic!()
            };
            (
                id,
                snapshot(shop_surface(), 1, 300)
                    .parts_with_offer(Offer::Keyed)
                    .unwrap()
                    .0,
            )
        };
        let (last, earlier) = parts.split_last().unwrap();
        assert!(!earlier.is_empty());
        for part in earlier {
            let next = r.answered(SHOP, (id, part, search), m.now, |_, _| Ok(m.now));
            send(&mut r, next, true);
        }
        let ready_at = m.now + S / 5;
        let first = r.answered(SHOP, (id, last, search), ready_at, |_, _| {
            Ok(ready_at + S / 10)
        });
        assert!(matches!(first, Some((KOKORO, ReadPart(..) | SeekPart(..)))));
        assert_eq!(r.deadline(), ready_at + FETCH_NS);
    }
}

#[test]
fn the_focus_wait_is_bounded_by_the_current_answer_or_fetch_deadline() {
    let mut m = Machine::new();
    let mut r = ready(&m);
    assert_eq!(m.active_until.get(), m.now + ANSWER_NS);
    let id = start(&mut r, &m);
    let first = reply(&mut r, &m, id, &keyed());
    assert_eq!(m.active_until.get(), m.now + ANSWER_NS);
    send(&mut r, Some(first), true);
    let until = r.deadline();
    m.now = until - 1;
    assert!(matches!(asks(&mut r, seek(1), &m), (KOKORO, SeekPart(..))));
    assert_eq!(m.active_until.get(), until);
}

#[test]
fn a_slow_foreground_check_cannot_extend_a_keyed_fetch() {
    let m = Machine::new();
    let mut r = ready(&m);
    let id = start(&mut r, &m);
    let first = reply(&mut r, &m, id, &keyed());
    send(&mut r, Some(first), true);
    let until = r.deadline();
    assert_eq!(until, m.now + FETCH_NS);
    let told = r.part(
        KOKORO,
        (7, WINDOW, 1),
        Request::Keyed(shop_surface(), query(true)),
        until - 1,
        |_, _| Ok(until),
    );
    assert_eq!(told, no(7, ReadError::NoAnswer));
    assert!(r.read.is_none());
}

#[test]
fn a_slow_foreground_check_cannot_extend_a_keyed_answer() {
    let m = Machine::new();
    let mut r = ready(&m);
    for part in [few(), keyed().remove(0)] {
        let id = start(&mut r, &m);
        let until = r.deadline();
        let told = r.answered(SHOP, (id, &part, true), until - 1, |_, _| Ok(until));
        assert_eq!(told, Some(no(7, ReadError::NoAnswer)));
        assert!(r.read.is_none() && r.owe.is_empty());
    }
}

#[test]
fn a_close_during_the_foreground_wait_stops_every_keyed_handoff() {
    let parts = keyed();
    for peer in [KOKORO, SHOP] {
        for stage in [
            "start",
            "next question",
            "first answer",
            "later answer",
            "lock",
        ] {
            let mut m = Machine::new();
            let mut r = ready(&m);
            let id = match stage {
                "start" | "lock" => None,
                _ => Some(start(&mut r, &m)),
            };
            if stage == "later answer" {
                let first = reply(&mut r, &m, id.unwrap(), &parts);
                send(&mut r, Some(first), true);
            }
            m.asked();
            m.close_on_active.set(Some(peer));
            m.locked = stage == "lock";
            let told = match stage {
                "start" | "lock" => asks(&mut r, seek(0), &m),
                "next question" => reply(&mut r, &m, id.unwrap(), &parts[..1]),
                "first answer" => reply(&mut r, &m, id.unwrap(), &[few()]),
                _ => asks(&mut r, seek(1), &m),
            };
            let why = if m.locked {
                ReadError::NotNow
            } else {
                ReadError::Gone
            };
            assert_eq!(told, no(7, why), "{stage}");
            assert_eq!(m.closed.get(), Some(peer));
            assert!(m.asked().ends_with(&["active", "live", "calm"]));
            assert!(r.read.is_none() && r.owe.is_empty());
        }
    }
}

#[test]
fn every_part_of_an_offer_needs_live_connections_after_the_wait() {
    for offer in [Offer::Keyed, Offer::Pointing] {
        let parts = snapshot(shop_surface(), 1, 300)
            .parts_with_offer(offer)
            .unwrap()
            .0;
        assert!(parts.len() > 2);
        for close_at in [0, 1, parts.len() - 1] {
            let m = Machine::new();
            let mut r = Reads::default();
            r.describes(SHOP);
            let (SHOP, Describe(id, ..)) = asks(&mut r, Read(3, WINDOW, 0), &m) else {
                panic!()
            };
            for bytes in &parts[..parts.len() - 1] {
                let told = r.message(SHOP, None, false, &Described(id, bytes.clone()), &m);
                send(&mut r, told, true);
            }
            for at in 0..=close_at {
                if at == close_at {
                    m.close_on_active.set(Some(SHOP));
                }
                let told = if at == 0 {
                    r.message(
                        SHOP,
                        None,
                        false,
                        &Described(id, parts.last().unwrap().clone()),
                        &m,
                    )
                    .unwrap()
                } else {
                    asks(&mut r, Read(3, WINDOW, at as u16), &m)
                };
                if at == close_at {
                    assert_eq!(told, no(3, ReadError::Gone), "{at}");
                } else {
                    assert!(matches!(told, (KOKORO, ReadPart(3, _))));
                }
                send(&mut r, Some(told), true);
            }
            assert!(!r.was_read(KOKORO, WINDOW, 43));
            assert!(r.read.is_none());
        }
    }
}

#[test]
fn a_bad_keyed_answer_is_never_retried_or_relayed() {
    let m = Machine::new();
    let mut r = ready(&m);
    let parts = keyed();
    let mut duplicate = parts.clone();
    // Two equal keys in the slots immediately after the header and count.
    duplicate[0].copy_within(10..18, 19);
    let mut mixed = parts.clone();
    mixed.last_mut().unwrap()[..4].copy_from_slice(b"SFA1");
    let mut truncated = parts.clone();
    truncated.last_mut().unwrap().pop();
    for bad in [
        duplicate,
        mixed,
        truncated,
        find::parts(&Err(Refused::NoColumn(19))).unwrap(),
        find::parts(&Ok(found(6, 10, false))).unwrap(),
    ] {
        let id = start(&mut r, &m);
        assert_eq!(reply(&mut r, &m, id, &bad), no(7, ReadError::Bad));
        assert!(r.read.is_none() && r.owe.is_empty());
    }
    // Even a reader that negotiated support cannot smuggle keys through plain Seek.
    let (_, Find(id, ..)) = asks(&mut r, Seek(7, WINDOW, 0, query(true)), &m) else {
        panic!()
    };
    assert_eq!(reply(&mut r, &m, id, &parts[..1]), no(7, ReadError::Bad));
    let id = start(&mut r, &m);
    let refusal = ReadFailed(id, ReadError::NotNow);
    assert_eq!(
        r.message(SHOP, None, false, &refusal, &m),
        Some(no(7, ReadError::NotNow))
    );
}

#[test]
fn a_refusal_at_the_deadline_cannot_revoke_a_mark_or_the_next_search() {
    let parts = keyed();
    for why in [ReadError::Gone, ReadError::NotDescribed, ReadError::NotNow] {
        for later_part in [false, true] {
            for (offset, timer_first) in [(-1, false), (0, false), (1, false), (0, true), (1, true)]
            {
                let mut m = Machine::new();
                let mut r = ready(&m);
                let id = start(&mut r, &m);
                if later_part {
                    let more = reply(&mut r, &m, id, &parts[..1]);
                    send(&mut r, Some(more), true);
                }
                // Dispatch can see the refusal before the next timer sweep.
                m.now = r.deadline().saturating_add_signed(offset);
                let expected = if offset < 0 { why } else { ReadError::NoAnswer };
                let failure = ReadFailed(id, why);
                let expired = timer_first.then(|| r.expire(m.now)).flatten();
                let dispatch = r.message(SHOP, None, false, &failure, &m);
                if timer_first {
                    assert_eq!(expired, Some(no(7, expected)));
                    assert_eq!(dispatch, None);
                } else {
                    assert_eq!(dispatch, Some(no(7, expected)));
                }
                assert!(r.read.is_none() && r.owe.is_empty());
                assert_eq!(r.expire(m.now), None);
                let next = start(&mut r, &m);
                assert_ne!(id, next);
                assert_eq!(r.message(SHOP, None, false, &failure, &m), None);
                assert!(r.read.is_some());
            }
        }
    }
}

#[test]
fn a_late_refusal_of_a_reread_is_a_timeout_even_before_the_timer_runs() {
    let mut m = Machine::new();
    let mut r = ready(&m);
    let (SHOP, Describe(id, ..)) = asks(&mut r, Read(4, WINDOW, 0), &m) else {
        panic!()
    };
    m.now = r.deadline();
    let failure = ReadFailed(id, ReadError::NotDescribed);
    assert_eq!(
        r.message(SHOP, None, false, &failure, &m),
        Some(no(4, ReadError::NoAnswer))
    );
    assert!(r.owe.is_empty() && r.read.is_none());
    assert_eq!(r.expire(m.now), None);
    assert!(r.was_read(KOKORO, WINDOW, 43));
}

#[test]
fn a_change_during_either_half_stops_the_keyed_search() {
    let parts = keyed();
    for fetch in [false, true] {
        for change in ["owner", "generation", "reader", "session", "lock", "front"] {
            let mut m = Machine::new();
            let mut r = ready(&m);
            let id = start(&mut r, &m);
            if fetch {
                let first = reply(&mut r, &m, id, &parts);
                send(&mut r, Some(first), true);
            }
            match change {
                "owner" => m.apps[1].0 = peer(9),
                "generation" => m.apps[1].2[0].0 += 1,
                "reader" => m.apps[0].0 = peer(9),
                "session" => m.apps[1].0.session += 1,
                "lock" => m.locked = true,
                _ => m.front = SHOP,
            }
            let told = if fetch {
                asks(&mut r, seek(1), &m)
            } else {
                reply(&mut r, &m, id, &parts[..1])
            };
            let why = match change {
                "lock" | "front" => ReadError::NotNow,
                _ => ReadError::Gone,
            };
            assert_eq!(told, no(7, why), "{change}");
            assert!(r.read.is_none() && r.owe.is_empty());
        }
    }
}

#[test]
fn revocation_and_late_answers_cannot_reestablish_the_offer() {
    let m = Machine::new();
    for change in ["reader", "owner", "window", "lock"] {
        let mut r = ready(&m);
        let id = start(&mut r, &m);
        match change {
            "reader" => assert_eq!(r.left(KOKORO, ReadError::Gone), None),
            "owner" => assert_eq!(r.left(SHOP, ReadError::Gone), Some(no(7, ReadError::Gone))),
            "window" => assert_eq!(
                r.keep_windows(SHOP, |_, w| w != WINDOW),
                Some(no(7, ReadError::Gone))
            ),
            _ => assert_eq!(r.lock(), Some(no(7, ReadError::NotNow))),
        }
        assert_eq!(
            r.message(SHOP, None, false, &Message::Found(id, few()), &m),
            None
        );
        assert!(r.owe.is_empty());
        assert!(!r.was_read(KOKORO, WINDOW, 43));
        assert_eq!(asks(&mut r, seek(0), &m), no(7, ReadError::Denied));
    }
}

#[test]
fn keyed_searches_share_debt_rate_and_deadlines_with_ordinary_reads() {
    let mut m = Machine::new();
    let mut r = ready(&m);
    let parts = keyed();
    let id = start(&mut r, &m);
    assert_eq!(r.deadline(), m.now + FIND_NS);
    m.now += FIND_NS - 1;
    let more = reply(&mut r, &m, id, &parts[..1]);
    assert_eq!(m.active_until.get(), m.now + 1);
    assert_eq!(r.deadline(), m.now + ANSWER_NS);
    assert_eq!(
        send(&mut r, Some(more.clone()), false),
        [more, no(7, ReadError::NoAnswer)]
    );
    assert!(r.owe.is_empty() && r.read.is_none());
    for _ in 1..OWED {
        start(&mut r, &m);
    }
    let last = start(&mut r, &m);
    // Both windows of the shop share the debt. Asking about its other
    // window does not retire the offer for this one.
    assert_eq!(asks(&mut r, Read(7, 43, 0), &m), no(7, ReadError::NoAnswer));
    assert_eq!(asks(&mut r, seek(0), &m), no(7, ReadError::NoAnswer));
    // The late answer settles all older debt without reaching a reader.
    assert_eq!(
        r.message(SHOP, None, false, &Message::Found(last, few()), &m),
        None
    );
    assert!(r.owe.is_empty());
    for _ in r.starts.len()..READS {
        let id = start(&mut r, &m);
        assert_eq!(
            reply(&mut r, &m, id, &[few()]),
            (KOKORO, SeekPart(7, few()))
        );
    }
    assert_eq!(asks(&mut r, seek(0), &m), no(7, ReadError::Busy));
    assert_eq!(asks(&mut r, Read(7, WINDOW, 0), &m), no(7, ReadError::Busy));
}
