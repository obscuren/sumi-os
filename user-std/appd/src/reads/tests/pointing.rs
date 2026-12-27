//! Include the last handoff to the channel. Preparing a reply does not deliver it.
use super::*;
use sumi_exchange::{
    semantics::Spot,
    wire::{Mark, Message::*},
};

fn send(reads: &mut Reads, told: Option<Told>, ok: bool) -> Vec<Told> {
    deliver(reads, told, ok).0
}
fn deliver(reads: &mut Reads, told: Option<Told>, ok: bool) -> (Vec<Told>, Option<Bring>) {
    let sent = RefCell::new(Vec::new());
    let bring = reads.send(told, |to, msg| {
        let wire = Message::decode(&msg.encode().unwrap()).unwrap();
        sent.borrow_mut().push((to, wire));
        ok
    });
    (sent.into_inner(), bring)
}
fn point() -> Message {
    Point(
        7,
        40,
        vec![Mark {
            number: 2,
            spot: Spot {
                node: 1,
                key: Some(4711),
            },
        }],
    )
}
fn describe(reads: &mut Reads, machine: &Machine, rows: u64, offer: bool) -> Told {
    reads.describes(SHOP);
    let request = asks(reads, Read(3, 40, 0), machine);
    let (SHOP, Describe(serial, 40, 0)) = request else {
        panic!("{request:?}")
    };
    send(reads, Some(request), true);
    let s = snapshot(
        Surface {
            generation: 43,
            ..surface(40)
        },
        1,
        rows,
    );
    let parts = if offer {
        s.parts_with_pointing().unwrap().0
    } else {
        s.parts().unwrap()
    };
    for bytes in parts {
        let told = reads
            .message(SHOP, None, false, &Described(serial, bytes), machine)
            .unwrap();
        match told {
            (KOKORO, ReadPart(3, _)) => return told,
            (SHOP, Describe(..)) => {
                send(reads, Some(told), true);
            }
            _ => panic!("{told:?}"),
        }
    }
    panic!("missing reply")
}
fn ready(machine: &Machine) -> Reads {
    let mut reads = Reads::default();
    let last = describe(&mut reads, machine, 1, true);
    assert!(!reads.was_read(KOKORO, 40, 43));
    let sent = send(&mut reads, Some(last), true);
    let [(KOKORO, ReadPart(3, bytes))] = sent.as_slice() else {
        panic!()
    };
    assert!(
        Assembler::new(Surface {
            generation: 43,
            ..surface(40)
        })
        .push_with_pointing(bytes)
        .unwrap()
        .unwrap()
        .1
    );
    assert!(reads.was_read(KOKORO, 40, 43));
    reads
}
fn start(reads: &mut Reads, m: &Machine) -> u64 {
    let q = asks(reads, point(), m);
    let (SHOP, Point(id, 40, _)) = q else {
        panic!("{q:?}")
    };
    assert_ne!(id, 7);
    send(reads, Some(q), true);
    id
}
fn placed(reads: &mut Reads, m: &Machine) {
    let id = start(reads, m);
    let t = reads.message(SHOP, None, false, &Pointed(id, vec![2]), m);
    assert_eq!(send(reads, t, true), [(KOKORO, Pointed(7, vec![2]))]);
}

#[test]
fn pointing_needs_a_window_that_was_read() {
    let mut m = Machine::new();
    let mut r = Reads::default();
    r.describes(SHOP);
    asks(&mut r, Windows(1), &m);
    assert_eq!(asks(&mut r, point(), &m), no(7, ReadError::Denied));
    let mut r = ready(&m);
    assert!(!r.was_read(EDIT, 40, 43));
    assert!(!r.was_read(KOKORO, 43, 41));
    assert!(!r.was_read(KOKORO, 40, 44));
    assert_eq!(
        asks(&mut r, Point(8, 43, vec![]), &m),
        no(8, ReadError::Denied)
    );
    m.apps[1].2[0].0 += 1;
    assert_eq!(asks(&mut r, point(), &m), no(7, ReadError::Denied));
    m.apps[1].2[0].0 -= 1;
    m.apps[1].0 = peer(8);
    assert_eq!(asks(&mut r, point(), &m), no(7, ReadError::Denied));
}
#[test]
fn pointing_needs_the_last_successfully_delivered_part() {
    for ok in [false, true] {
        let m = Machine::new();
        let mut r = Reads::default();
        let first = describe(&mut r, &m, 300, true);
        send(&mut r, Some(first), true);
        assert!(r.read.is_some());
        for at in 1..32 {
            assert!(!r.was_read(KOKORO, 40, 43));
            let next = asks(&mut r, Read(3, 40, at), &m);
            assert!(matches!(next, (KOKORO, ReadPart(3, _))));
            let last = r.read.is_none();
            assert!(!r.was_read(KOKORO, 40, 43));
            send(&mut r, Some(next), !last || ok);
            if last {
                break;
            }
        }
        assert_eq!(r.was_read(KOKORO, 40, 43), ok);
    }
}
#[test]
fn an_app_that_does_not_describe_gets_no_marks() {
    let m = Machine::new();
    let mut r = Reads::default();
    assert_eq!(asks(&mut r, point(), &m), no(7, ReadError::NotDescribed));
    let last = describe(&mut r, &m, 1, false);
    send(&mut r, Some(last), true);
    assert_eq!(asks(&mut r, point(), &m), no(7, ReadError::NotDescribed));
    assert_eq!(
        r.message(KOKORO, kokoro(), false, &Light(40, 2, true), &m),
        None
    );
}
#[test]
fn a_locked_session_is_not_pointed_at() {
    let mut m = Machine::new();
    let mut r = ready(&m);
    m.asked();
    for app in [None, APPS.iter().find(|app| app.rights.shell)] {
        assert_eq!(
            r.message(KOKORO, app, false, &point(), &m),
            Some(no(7, ReadError::Denied))
        );
        assert_eq!(r.message(KOKORO, app, false, &Light(40, 2, true), &m), None);
    }
    assert!(m.asked().is_empty());
    assert_eq!(
        r.message(KOKORO, kokoro(), true, &point(), &m),
        Some(no(7, ReadError::NotNow))
    );
    m.locked = true;
    assert_eq!(asks(&mut r, point(), &m), no(7, ReadError::NotNow));
    m.locked = false;
    m.front = SHOP;
    m.asked();
    placed(&mut r, &m);
    assert!(!m.asked().contains(&"active"));
    assert_eq!(asks(&mut r, Read(9, 40, 0), &m), no(9, ReadError::NotNow));
    m.locked = true;
    assert_eq!(
        r.message(KOKORO, kokoro(), false, &Light(40, 2, true), &m),
        None
    );
    let told = r.lock();
    assert!(matches!(send(&mut r,told,true).as_slice(),[(SHOP,Point(_,40,v))] if v.is_empty()));
    assert!(!r.was_read(KOKORO, 40, 43));
}
#[test]
fn marks_go_when_the_reader_ends() {
    let m = Machine::new();
    for answered in [true, false] {
        let mut r = ready(&m);
        let id = start(&mut r, &m);
        if answered {
            let t = r.message(SHOP, None, false, &Pointed(id, vec![2]), &m);
            send(&mut r, t, true);
        }
        let t = r.left(KOKORO, ReadError::Gone);
        assert!(matches!(send(&mut r,t,true).as_slice(),[(SHOP,Point(_,40,v))] if v.is_empty()));
        assert_eq!(
            r.message(SHOP, None, false, &Pointed(id, vec![2]), &m),
            None
        );
        assert!(!r.was_read(KOKORO, 40, 43));
    }
}

#[test]
fn only_the_owner_can_answer_and_only_with_requested_numbers_once() {
    let m = Machine::new();
    for (numbers, wanted) in [
        (vec![2], Pointed(7, vec![2])),
        (vec![], Pointed(7, vec![])),
        (vec![2, 2], ReadFailed(7, ReadError::Bad)),
        (vec![9], ReadFailed(7, ReadError::Bad)),
    ] {
        let mut r = ready(&m);
        let id = start(&mut r, &m);
        for (from, msg) in [
            (EDIT, Pointed(id, vec![2])),
            (SHOP, Pointed(id + 1, vec![2])),
            (EDIT, ReadFailed(id, ReadError::Gone)),
        ] {
            assert_eq!(r.message(from, None, false, &msg, &m), None);
        }
        let reply = Pointed(id, numbers);
        let told = r.message(SHOP, None, false, &reply, &m);
        let sent = send(&mut r, told, true);
        assert_eq!(sent[0], (KOKORO, wanted));
        if matches!(sent[0].1, ReadFailed(..)) {
            assert!(matches!(&sent[1..], [(SHOP,Point(_,40,v))] if v.is_empty()));
        }
        assert_eq!(r.message(SHOP, None, false, &reply, &m), None);
    }
}

#[test]
fn a_busy_target_has_room_for_a_clear_and_the_last_highlight_survives() {
    let m = Machine::new();
    let mut r = ready(&m);
    let light = |r: &mut Reads, n, bring| {
        let t = r.message(KOKORO, kokoro(), false, &Light(40, n, bring), &m);
        send(r, t, true)
    };
    assert!(light(&mut r, 2, true).is_empty());
    placed(&mut r, &m);
    assert!(light(&mut r, 3, true).is_empty());
    assert_eq!(light(&mut r, 2, false), [(SHOP, Light(40, 2, false))]);
    for _ in 0..1000 {
        assert!(light(&mut r, 2, true).is_empty());
        assert!(light(&mut r, 0, false).is_empty());
    }
    let receipt = |r: &mut Reads, peer, mess| {
        let t = r.message(peer, None, false, &mess, &m);
        send(r, t, true)
    };
    assert!(receipt(&mut r, EDIT, Light(40, 2, false)).is_empty());
    assert!(receipt(&mut r, SHOP, Light(40, 2, true)).is_empty());
    assert_eq!(
        receipt(&mut r, SHOP, Light(40, 2, false)),
        [(SHOP, Light(40, 2, true))]
    );
    assert_eq!(
        receipt(&mut r, SHOP, Light(40, 2, true)),
        [(SHOP, Light(40, 0, false))]
    );
    let lock = r.lock();
    assert!(matches!(send(&mut r,lock,true).as_slice(),[(SHOP,Point(_,40,v))] if v.is_empty()));
    assert!(receipt(&mut r, SHOP, Light(40, 0, false)).is_empty());
}

#[test]
fn a_click_waits_behind_two_hundred_hovers_and_brings_its_window_once() {
    let mut m = Machine::new();
    let mut r = ready(&m);
    placed(&mut r, &m);
    m.front = EDIT;
    m.asked();
    let hover = Light(40, 2, false);
    let click = Light(40, 2, true);
    for i in 0..200 {
        let t = r.message(KOKORO, kokoro(), false, &hover, &m);
        let (sent, bring) = deliver(&mut r, t, true);
        assert_eq!(sent.len(), usize::from(i == 0));
        assert!(bring.is_none());
    }
    let deadline = m.now + ANSWER_NS;
    for msg in [&click, &Light(40, 0, true)] {
        let t = r.message(KOKORO, kokoro(), false, msg, &m);
        assert_eq!(deliver(&mut r, t, true), (vec![], None));
    }
    for (from, msg) in [(EDIT, &hover), (SHOP, &click)] {
        let t = r.message(from, None, false, msg, &m);
        assert_eq!(deliver(&mut r, t, true), (vec![], None));
    }
    m.now += ANSWER_NS - 1;
    let t = r.message(SHOP, None, false, &hover, &m);
    let (sent, bring) = deliver(&mut r, t.clone(), true);
    assert_eq!(sent, [(SHOP, click.clone())]);
    let bring = bring.unwrap();
    assert_eq!(bring.deadline(), deadline);
    assert_eq!((bring.reader, bring.owner), (KOKORO, SHOP));
    assert_eq!(
        bring.surface,
        Surface {
            generation: 43,
            ..surface(40)
        }
    );
    assert_eq!(deliver(&mut r, t, true), (vec![], None));
    let t = r.message(SHOP, None, false, &click, &m);
    assert_eq!(
        deliver(&mut r, t, true),
        (vec![(SHOP, Light(40, 0, false))], None)
    );
    let t = r.message(SHOP, None, false, &click, &m);
    assert_eq!(deliver(&mut r, t, true), (vec![], None));
    assert!(!m.asked().contains(&"active"));
}

/// Print Shop and Edit have both accepted number 2. Print Shop has not
/// yet echoed the hover that preceded the first click.
fn waiting_in_shop(m: &Machine) -> Reads {
    let mut r = ready(m);
    placed(&mut r, m);
    r.describes(EDIT);
    let q = asks(&mut r, Read(4, 41, 0), m);
    let (EDIT, Describe(id, 41, 0)) = q else {
        panic!()
    };
    send(&mut r, Some(q), true);
    let s = snapshot(
        Surface {
            generation: 40,
            ..surface(41)
        },
        1,
        1,
    );
    let bytes = s.parts_with_pointing().unwrap().0.remove(0);
    let t = r.message(EDIT, None, false, &Described(id, bytes), m);
    send(&mut r, t, true);
    let Point(_, _, marks) = point() else {
        panic!()
    };
    let q = asks(&mut r, Point(8, 41, marks), m);
    let (EDIT, Point(id, 41, _)) = q else {
        panic!()
    };
    send(&mut r, Some(q), true);
    let t = r.message(EDIT, None, false, &Pointed(id, vec![2]), m);
    assert_eq!(send(&mut r, t, true), [(KOKORO, Pointed(8, vec![2]))]);
    let t = asks(&mut r, Light(40, 2, false), m);
    send(&mut r, Some(t), true);
    for msg in [Light(40, 2, true), Light(40, 0, false)] {
        let t = r.message(KOKORO, kokoro(), false, &msg, m);
        assert_eq!(deliver(&mut r, t, true), (vec![], None));
    }
    r
}

#[test]
fn a_new_click_in_another_window_wins_in_either_receipt_order() {
    let m = Machine::new();
    for (busy, shop_first) in [(false, false), (true, false), (true, true)] {
        let mut r = waiting_in_shop(&m);
        let hover = Light(41, 2, false);
        let click = Light(41, 2, true);
        if busy {
            let t = asks(&mut r, hover.clone(), &m);
            send(&mut r, Some(t), true);
        }
        let shop_receipt = |r: &mut Reads| {
            let t = r.message(SHOP, None, false, &Light(40, 2, false), &m);
            // Only the pending hover clear survives.
            assert_eq!(
                deliver(r, t, true),
                (vec![(SHOP, Light(40, 0, false))], None)
            );
        };
        let mut t = r.message(KOKORO, kokoro(), false, &click, &m);
        if busy {
            assert_eq!(deliver(&mut r, t, true), (vec![], None));
            if shop_first {
                shop_receipt(&mut r);
            }
            t = r.message(EDIT, None, false, &hover, &m);
        }
        let (sent, bring) = deliver(&mut r, t, true);
        assert_eq!(sent, [(EDIT, click)]);
        let b = bring.unwrap();
        assert_eq!((b.owner, b.surface.window), (EDIT, 41));
        if !shop_first {
            shop_receipt(&mut r);
        }
    }
}

#[test]
fn a_hover_clear_or_refused_click_elsewhere_keeps_the_waiting_click() {
    let m = Machine::new();
    let mut r = waiting_in_shop(&m);
    for msg in [Light(41, 2, false), Light(41, 0, true), Light(41, 3, true)] {
        let t = r.message(KOKORO, kokoro(), false, &msg, &m);
        assert!(deliver(&mut r, t, true).1.is_none());
    }
    let t = r.message(SHOP, None, false, &Light(40, 2, false), &m);
    let (sent, bring) = deliver(&mut r, t, true);
    assert_eq!(sent, [(SHOP, Light(40, 2, true))]);
    assert_eq!(bring.unwrap().owner, SHOP);
}

#[test]
fn only_a_delivered_click_on_an_accepted_number_can_bring_a_window() {
    let m = Machine::new();
    let mut r = ready(&m);
    placed(&mut r, &m);
    let click = Light(40, 2, true);
    for (app, protected, msg) in [
        (None, false, &click),
        (kokoro(), true, &click),
        (kokoro(), false, &Light(40, 3, true)),
        (kokoro(), false, &Light(43, 2, true)),
    ] {
        let t = r.message(KOKORO, app, protected, msg, &m);
        assert_eq!(deliver(&mut r, t, true), (vec![], None));
    }
    let t = asks(&mut r, click.clone(), &m);
    assert_eq!(
        deliver(&mut r, Some(t), false),
        (vec![(SHOP, click.clone())], None)
    );
    let t = r.message(SHOP, None, false, &click, &m);
    assert_eq!(deliver(&mut r, t, true), (vec![], None));
    let t = asks(&mut r, click.clone(), &m);
    let (sent, bring) = deliver(&mut r, Some(t), true);
    assert_eq!(sent, [(SHOP, click.clone())]);
    assert!(bring.is_some());
    let t = r.message(SHOP, None, false, &click, &m);
    assert_eq!(deliver(&mut r, t, true), (vec![], None));
}

#[test]
fn a_waiting_click_cannot_survive_revocation_or_a_new_list() {
    for change in [
        "lock",
        "pending lock",
        "reader",
        "owner",
        "generation",
        "list",
    ] {
        let mut m = Machine::new();
        let mut r = ready(&m);
        placed(&mut r, &m);
        let hover = Light(40, 2, false);
        let t = asks(&mut r, hover.clone(), &m);
        send(&mut r, Some(t), true);
        let t = r.message(KOKORO, kokoro(), false, &Light(40, 2, true), &m);
        assert_eq!(deliver(&mut r, t, true), (vec![], None));
        match change {
            "lock" => {
                let t = r.lock();
                send(&mut r, t, true);
            }
            "pending lock" => m.locked = true,
            "reader" => {
                let t = r.left(KOKORO, ReadError::Gone);
                send(&mut r, t, true);
            }
            "owner" => m.apps[1].0 = peer(8),
            "generation" => m.apps[1].2[0].0 += 1,
            "list" => placed(&mut r, &m),
            _ => unreachable!(),
        }
        let t = r.message(SHOP, None, false, &hover, &m);
        assert_eq!(deliver(&mut r, t, true), (vec![], None), "{change}");
    }
}

#[test]
fn a_late_receipt_drops_a_queued_click_but_still_releases_the_next_hover() {
    let mut m = Machine::new();
    let mut r = ready(&m);
    placed(&mut r, &m);
    let hover = Light(40, 2, false);
    let t = asks(&mut r, hover.clone(), &m);
    assert_eq!(send(&mut r, Some(t), true), [(SHOP, hover.clone())]);
    for msg in [Light(40, 2, true), Light(40, 0, false)] {
        let t = r.message(KOKORO, kokoro(), false, &msg, &m);
        assert!(send(&mut r, t, true).is_empty());
    }
    m.now += ANSWER_NS;
    let t = r.message(SHOP, None, false, &hover, &m);
    assert_eq!(send(&mut r, t, true), [(SHOP, Light(40, 0, false))]);
}

#[test]
fn only_the_live_sheet_in_this_session_can_follow_a_delivered_click() {
    use crate::{Intent, Outcome, Owner, Profile, Session};
    use sumi_proto::app::termination::Reason;

    let m = Machine::new();
    let mut r = ready(&m);
    placed(&mut r, &m);
    let t = asks(&mut r, Light(40, 2, true), &m);
    let request = deliver(&mut r, Some(t), true).1.unwrap();
    let mut broker = Session::new(KOKORO.session, KOKORO.uid).unwrap();
    let mut launch = |p: Peer| {
        let profile = Profile {
            installation: [p.app as u8; 32],
            multiple: false,
            document: false,
            background: false,
        };
        let i = broker
            .submit(profile, None, Intent::Launch, 1, 100, ())
            .unwrap()
            .instance;
        broker
            .bind(
                i,
                Owner {
                    pid: p.pid,
                    app: p.app,
                    uid: p.uid,
                },
            )
            .unwrap();
        i
    };
    let reader = launch(KOKORO);
    let owner = launch(SHOP);
    let wrong = launch(EDIT);
    let allowed = |b: &Session<()>| b.may_bring(&request, reader, kokoro(), owner, m.now);
    for holder in [None, Some(wrong)] {
        broker.sheet = holder;
        assert!(!allowed(&broker));
    }
    broker.sheet = Some(reader);
    assert!(allowed(&broker));
    for app in [None, Some(crate::system::terminal())] {
        assert!(!broker.may_bring(&request, reader, app, owner, m.now));
    }
    assert!(!broker.may_bring(&request, reader, kokoro(), wrong, m.now));
    assert!(!broker.may_bring(&request, reader, kokoro(), owner, m.now + ANSWER_NS));
    let _ = broker.lock(true);
    assert!(!allowed(&broker));
    let _ = broker.lock(false);
    let attempt = broker.prepare(Reason::Logout).unwrap();
    assert!(!allowed(&broker));
    broker
        .finish(attempt, crate::termination::Decision::Abort)
        .unwrap();
    broker.reject(reader, Outcome::Lost);
    assert!(!allowed(&broker));
}

#[test]
fn the_driver_uses_the_live_readers_lease_and_the_exact_delivered_target() {
    let text = clients();
    let bring = function(&text, "fnbring(", "fnmessage(");
    in_order(
        bring,
        &[
            "let(i,client)=self.clients.iter().find(|(_,c)|c.peer==who)?;",
            "letchild=children.get(i)?;",
            "child.instance==*i&&peer(child)==who&&child.running_now()",
            "matches!(wait_one(raw(&client.exchange),SIG_PEER_CLOSED,0),Err(Error::TimedOut))",
            "lettarget=request.surface;",
            "if!desk.protected&&letSome(reader)=live(request.reader)&&letSome(owner)=live(request.owner)",
            "&&letOk(place)=reader.place()&&place.connected()",
            "&&owner.live_surface((target.generation,target.window))",
            "&&broker.may_bring(&request,reader.instance,reader.system(),owner.instance,clock_get())",
            "&&(desk.calm)(){letuntil=request.deadline().min(deadline_after(FRONT_NS));",
            "let_=place.bring(target.generation,target.window,until);}",
        ],
    );
    let guest = code(include_str!("../../guest.rs"));
    let live = function(&guest, "fnlive_surface(", "pubfnwindows(");
    in_order(
        live,
        &[
            "lease.identity()==pair&&lease.connected()",
            "self._lease.as_ref().is_some_and(live)",
            "self.roots.iter().any(|(lease,reply)|",
            "live(lease)&&reply.as_ref().is_none_or(",
            "matches!(wait_one(raw(h),SIG_PEER_CLOSED,0),Err(Error::TimedOut))",
        ],
    );
    let admission = code(include_str!("../../admission.rs"));
    assert!(
        admission
            .contains("self.update(&mutbring(self.binding,generation,window,until),BRING,until)")
    );
    assert!(admission.contains("fnconnected(&self)->bool{matches!(wait_one(raw(&self.connection),SIG_PEER_CLOSED,0),Err(Error::TimedOut))}"));
}

#[test]
fn a_clear_waits_for_room_and_cannot_erase_a_new_list() {
    let m = Machine::new();
    for locked in [true, false] {
        let mut r = ready(&m);
        placed(&mut r, &m);
        let t = if locked {
            r.lock()
        } else {
            r.left(KOKORO, ReadError::Gone)
        };
        let clear = send(&mut r, t, false);
        assert!(matches!(clear.as_slice(), [(SHOP, Point(_, 40, empty))] if empty.is_empty()));
        assert!(!r.was_read(KOKORO, 40, 43));
        let at = r.deadline();
        assert!(at > 0 && at < u64::MAX);
        let t = r.expire(at - 1);
        assert!(send(&mut r, t, true).is_empty());
        let t = r.expire(at);
        assert_eq!(send(&mut r, t, false), clear);
        let next = r.deadline();
        assert!(next > at && next < u64::MAX);
        let t = r.expire(next);
        assert_eq!(send(&mut r, t, true), clear);
        assert_eq!(r.deadline(), u64::MAX);
        let last = describe(&mut r, &m, 1, true);
        send(&mut r, Some(last), true);
        placed(&mut r, &m);
        let t = r.expire(next + S);
        assert!(send(&mut r, t, true).is_empty());
        assert_eq!(
            asks(&mut r, Light(40, 2, false), &m),
            (SHOP, Light(40, 2, false))
        );
    }
}

#[test]
fn a_pending_clear_ends_with_the_original_owner_or_window() {
    let m = Machine::new();
    for owner_gone in [true, false] {
        let mut r = ready(&m);
        placed(&mut r, &m);
        let lock = r.lock();
        send(&mut r, lock, false);
        let at = r.deadline();
        assert!(at < u64::MAX);
        let t = if owner_gone {
            r.left(SHOP, ReadError::Gone)
        } else {
            r.keep_windows(SHOP, |g, w| (g, w) == (44, 40))
        };
        assert!(send(&mut r, t, true).is_empty());
        let t = r.expire(at);
        assert!(send(&mut r, t, true).is_empty());
        assert_eq!(r.deadline(), u64::MAX);
    }
}

#[test]
fn a_later_successful_point_replaces_a_stalled_clear() {
    let m = Machine::new();
    let mut r = ready(&m);
    placed(&mut r, &m);
    let lock = r.lock();
    send(&mut r, lock, false);
    let at = r.deadline();
    assert!(at < u64::MAX);
    let last = describe(&mut r, &m, 1, true);
    send(&mut r, Some(last), true);
    placed(&mut r, &m);
    let t = r.expire(at);
    assert!(send(&mut r, t, true).is_empty());
    assert_eq!(r.deadline(), u64::MAX);
}

#[test]
fn a_hung_owner_cannot_fill_the_channel_and_a_late_answer_only_settles_debt() {
    let m = Machine::new();
    let mut r = ready(&m);
    let mut last = 0;
    for _ in 0..OWED {
        last = start(&mut r, &m);
        let until = r.deadline();
        assert_eq!(until, m.now() + ANSWER_NS);
        let t = r.expire(until);
        let sent = send(&mut r, t, true);
        assert!(sent.contains(&no(7, ReadError::NoAnswer)));
        assert!(
            sent.iter()
                .any(|t| matches!(t,(SHOP,Point(_,40,v)) if v.is_empty()))
        );
    }
    assert_eq!(asks(&mut r, point(), &m), no(7, ReadError::NoAnswer));
    assert_eq!(asks(&mut r, Read(3, 40, 0), &m), no(3, ReadError::NoAnswer));
    assert_eq!(
        r.message(SHOP, None, false, &Pointed(last, vec![2]), &m),
        None
    );
    assert_eq!(
        r.message(KOKORO, kokoro(), false, &Light(40, 2, true), &m),
        None
    );
    placed(&mut r, &m);
}

#[test]
fn losing_the_window_during_a_request_never_clears_its_replacement() {
    let m = Machine::new();
    let mut r = ready(&m);
    let id = start(&mut r, &m);
    let t = r.keep_windows(SHOP, |g, w| (g, w) == (44, 40));
    assert_eq!(send(&mut r, t, true), [no(7, ReadError::Gone)]);
    assert_eq!(
        r.message(SHOP, None, false, &Pointed(id, vec![2]), &m),
        None
    );
    assert!(!r.was_read(KOKORO, 40, 43));
    let lock = r.lock();
    assert!(send(&mut r, lock, true).is_empty());
}

#[test]
fn a_failed_send_or_an_owner_refusal_never_answers_a_different_read() {
    let m = Machine::new();
    for failure in ["request", "answer", "refusal"] {
        let mut r = ready(&m);
        let q = asks(&mut r, point(), &m);
        let (SHOP, Point(id, 40, _)) = q else {
            panic!()
        };
        let other = asks(&mut r, Read(8, 43, 0), &m);
        let (SHOP, Describe(read, 43, 0)) = other else {
            panic!()
        };
        assert_ne!(id, read);
        let sent = send(&mut r, Some(q), failure != "request");
        if failure == "request" {
            assert_eq!(sent[1], no(7, ReadError::NoAnswer));
        } else {
            let reply = if failure == "refusal" {
                ReadFailed(id, ReadError::Denied)
            } else {
                Pointed(id, vec![2])
            };
            let t = r.message(SHOP, None, false, &reply, &m);
            let sent = send(&mut r, t, false);
            if failure == "refusal" {
                assert_eq!(sent[0], no(7, ReadError::NoAnswer));
            }
            assert!(matches!(&sent[1],(SHOP,Point(_,40,v)) if v.is_empty()));
        }
        assert_eq!(
            r.message(SHOP, None, false, &ReadFailed(read, ReadError::Gone), &m),
            Some(no(8, ReadError::Gone))
        );
    }
}
