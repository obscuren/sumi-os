//! A broker has a separate admission connection for each window. Run its
//! request against the desk, including the sheet's hold and the next frame.
use super::*;
use crate::observe::{Admission, Owner};
use sumi_proto::{
    ACCESS_DENIED, BAD_MESSAGE, NOT_FOUND, Stamp,
    window::admission::{Binding, bring},
};

const CONN: u64 = 20;
const OTHER: u64 = 21;
const EXPIRES: u64 = 12 * S;

fn message(sheet: Binding, generation: u64, window: u64) -> [u8; 76] {
    let mut msg = bring(sheet, generation, window, EXPIRES);
    sumi_proto::header::set_txid(&mut msg, 3).unwrap();
    msg
}

fn leases(s: &mut Stage, window: u64) -> [Admission; 2] {
    let broker = Stamp {
        pid: 40,
        app: 4,
        uid: 1,
        ..Default::default()
    };
    [ID, window].map(|launch| {
        let sheet = launch == ID;
        let (pid, app, uid) = if sheet { (90, 9, 1) } else { (60, 6, 1) };
        s.w.d.owners.insert(launch, Owner { pid, app, uid });
        Admission {
            owner: if sheet { CONN } else { OTHER },
            broker: Some(broker),
            binding: Binding {
                generation: 7,
                launch,
                pid,
                app,
                uid,
            },
            scoped: true,
            component: false,
            direct: false,
            sheet,
            client: Some(Grants::scoped(0, sheet)),
        }
    })
}

fn ask(s: &mut Stage, leases: &[Admission], msg: &[u8], handles: usize) -> Result<(), Status> {
    let stamp = leases[0].broker.unwrap();
    let find = |id| leases.iter().find(|a| a.binding.launch == id).copied();
    s.w.d
        .bring_by(&s.w.l, (CONN, &stamp), handles, msg, find, || s.now)
}

#[test]
fn a_stalled_desktop_cannot_follow_a_click_at_or_after_its_deadline() {
    for delay in [0, 1, S] {
        let mut s = Stage::new();
        s.super_space();
        s.turn();
        let pair = leases(&mut s, 7);
        let msg = message(pair[0].binding, 7, 7);
        s.now = EXPIRES + delay;
        assert_eq!(ask(&mut s, &pair, &msg, 0), Err(UNAVAILABLE));
        s.turn();
        assert!(s.sheet_has_keys());
        assert_eq!(s.w.d.desktop(), 1);
        assert!(!s.w.d.focused(7));
    }
}

#[test]
fn only_the_sheets_place_brings_a_window_forward() {
    let mut s = Stage::new();
    s.super_space();
    s.turn();
    let [sheet, target] = leases(&mut s, 7);
    let broker = sheet.broker.unwrap();
    let msg = message(sheet.binding, 7, 7);
    let mut reject = |leases: &[Admission], msg: &[u8], handles, status| {
        assert_eq!(ask(&mut s, leases, msg, handles), Err(status));
        assert!(s.sheet_has_keys());
        assert_eq!(s.w.d.desktop(), 1);
    };
    let pair = [sheet, target];
    reject(&pair, &msg, 1, BAD_MESSAGE);
    reject(&pair, &msg[..68], 0, BAD_MESSAGE);
    reject(&pair, &message(sheet.binding, 8, 7), 0, NOT_FOUND);
    reject(&pair, &message(sheet.binding, 7, 6), 0, NOT_FOUND);
    reject(&pair, &message(sheet.binding, 7, ID), 0, ACCESS_DENIED);
    let stale = Binding {
        pid: 91,
        ..sheet.binding
    };
    reject(&pair, &message(stale, 7, 7), 0, NOT_FOUND);
    reject(&[sheet], &msg, 0, NOT_FOUND);
    for i in [0, 1] {
        let a = pair[i];
        for bad in [
            Admission {
                component: true,
                ..a
            },
            Admission { direct: true, ..a },
            Admission { scoped: false, ..a },
            Admission {
                sheet: !a.sheet,
                ..a
            },
            Admission {
                owner: pair[1 - i].owner,
                ..a
            },
        ] {
            let mut changed = pair;
            changed[i] = bad;
            reject(&changed, &msg, 0, ACCESS_DENIED);
        }
        let mut retired = pair;
        retired[i].client = None;
        reject(&retired, &msg, 0, NOT_FOUND);
    }
    let mut wrong = sheet;
    wrong.client = Some(grants()); // Every operation, but no sheet.
    reject(&[wrong, target], &msg, 0, ACCESS_DENIED);
    wrong.client = Some(Grants {
        operations: 0,
        ..place()
    });
    reject(&[wrong, target], &msg, 0, UNAVAILABLE);
    wrong.client = Some(Grants {
        operations: 1 << ACTIVATE,
        ..place()
    });
    reject(&[wrong, target], &msg, 0, UNAVAILABLE);
    let mut stale = target;
    stale.binding.generation += 1;
    reject(&[sheet, stale], &msg, 0, NOT_FOUND);
    let mut other = target;
    other.binding.uid += 1;
    // The owner that drew it and the lease disagree.
    reject(&[sheet, other], &msg, 0, NOT_FOUND);
    let outsider = Stamp { gid: 1, ..broker };
    for issuer in [None, Some(outsider)] {
        let other = Admission {
            broker: issuer,
            ..target
        };
        reject(&[sheet, other], &msg, 0, ACCESS_DENIED);
    }
    let find = |id| pair.into_iter().find(|a| a.binding.launch == id);
    assert_eq!(
        s.w.d
            .bring_by(&s.w.l, (CONN, &outsider), 0, &msg, find, || s.now),
        Err(ACCESS_DENIED)
    );
    // Even if the lease and its window agree, another account is out of bounds.
    s.w.d.owners.get_mut(&7).unwrap().uid = other.binding.uid;
    assert_eq!(ask(&mut s, &[sheet, other], &msg, 0), Err(ACCESS_DENIED));
    s.w.d.owners.get_mut(&7).unwrap().uid = target.binding.uid;
    assert!(s.sheet_has_keys());
    s.now = EXPIRES - 1;
    ask(&mut s, &pair, &msg, 0).unwrap();
    s.turn();
    assert_eq!(s.w.d.desktop(), 2);
    assert!(s.w.d.focused(7));
}

#[test]
fn bringing_a_window_restores_it_without_sending_the_held_key() {
    for mut s in [Stage::new(), Stage::window()] {
        s.super_space();
        s.turn();
        let at = s.at();
        let pair = leases(&mut s, 6);
        let msg = message(pair[0].binding, 7, 6);
        assert!(s.w.d.saved(6).unwrap().minimized);
        s.event(KEY, ENTER, 1, 0);
        assert_eq!(s.heard(), [(ID, ENTER)]);
        ask(&mut s, &pair, &msg, 0).unwrap();
        s.turn();
        assert!(!s.w.d.saved(6).unwrap().minimized);
        assert!(s.w.d.focused(6));
        assert_eq!(s.at(), at);
        s.event(KEY, ENTER, 2, 0);
        s.event(KEY, ENTER, 0, 0);
        assert_eq!(s.got.len(), 1);
        s.pause();
        s.letters(&[B]);
        assert_eq!(s.heard(), [(ID, ENTER), (6, B)]);
        // The target stays in front after the sheet goes.
        s.end();
        s.turn();
        assert!(s.w.d.focused(6));
        assert_eq!(ask(&mut s, &pair, &msg, 0), Err(NOT_FOUND));
    }
}

#[test]
fn the_window_form_may_bring_after_a_focus_change_but_not_while_locked() {
    let mut s = Stage::window();
    let pair = leases(&mut s, 2);
    let msg = message(pair[0].binding, 7, 2);
    assert!(s.w.d.focused(1));
    s.lock(true);
    assert_eq!(s.at(), WINDOW);
    assert_eq!(ask(&mut s, &pair, &msg, 0), Err(UNAVAILABLE));
    assert!(s.w.d.focused(1));
    s.lock(false);
    ask(&mut s, &pair, &msg, 0).unwrap();
    s.turn();
    assert!(s.w.d.focused(2));
    assert_eq!(s.at(), WINDOW);
}

#[test]
fn bringing_a_window_stops_at_a_prompt_lock_or_lost_sheet() {
    let mut s = Stage::new();
    let pair = leases(&mut s, 6);
    let msg = message(pair[0].binding, 7, 6);
    let refuse = |s: &mut Stage| {
        assert_eq!(ask(s, &pair, &msg, 0), Err(UNAVAILABLE));
        assert!(s.w.d.saved(6).unwrap().minimized);
    };
    refuse(&mut s); // Closed
    s.draws = false;
    s.super_space();
    s.letters(&[A]);
    refuse(&mut s); // Still waiting for its picture
    s.draw();
    s.turn();
    s.turn();
    assert_eq!(s.heard(), [(ID, A)]);
    s.epoch += 1;
    let mut prompt = state(s.epoch, false);
    prompt.foreground = true;
    s.w.d.state(prompt).unwrap();
    s.turn();
    refuse(&mut s);
    s.seat(true);
    s.seat(false); // Another console
    refuse(&mut s);
    s.seat(true);
    s.lock(true);
    refuse(&mut s);
    s.lock(false);
    s.draws = true;
    s.super_space();
    s.turn();
    s.w.d.lease(false);
    refuse(&mut s);
    s.w.d.lease(true);
    s.w.d.retire_surface(6, s.now);
    assert_eq!(ask(&mut s, &pair, &msg, 0), Err(NOT_FOUND));
    assert!(s.sheet_has_keys());
}

#[test]
fn a_delayed_bring_never_sends_the_end_of_a_line_to_the_other_program() {
    for mut s in [Stage::new(), Stage::window()] {
        s.super_space();
        s.turn();
        let pair = leases(&mut s, 6);
        let msg = message(pair[0].binding, 7, 6);
        // The click or Return is still waiting for a previous highlight
        // when the person starts a new line in Kokoro.
        s.key(ENTER, 0);
        s.event(KEY, A, 1, 0);
        assert_eq!(s.heard(), [(ID, ENTER), (ID, A)]);
        ask(&mut s, &pair, &msg, 0).unwrap();
        s.turn();
        assert!(s.w.d.focused(6));
        s.event(KEY, A, 2, 0);
        s.event(KEY, A, 0, 0);
        s.letters(&[B, ENTER]);
        assert_eq!(s.got.len(), 3);
        assert_eq!(s.heard(), [(ID, ENTER), (ID, A)]);
        s.pause();
        s.letters(&[C]);
        assert_eq!(s.heard(), [(ID, ENTER), (ID, A), (6, C)]);
    }
}

#[test]
fn the_broker_cannot_queue_letters_for_an_unseen_window() {
    for mut s in [Stage::new(), Stage::window()] {
        s.super_space();
        s.turn();
        let pair = leases(&mut s, 6);
        let msg = message(pair[0].binding, 7, 6);
        s.shows = false;
        ask(&mut s, &pair, &msg, 0).unwrap();
        s.turn();
        s.letters(&[A]);
        s.shows = true;
        s.turn();
        s.turn();
        assert!(s.w.d.focused(6));
        s.letters(&[ENTER]);
        assert!(s.heard().is_empty());
        s.pause();
        s.letters(&[C]);
        assert_eq!(s.heard(), [(6, C)]);
    }
}

#[test]
fn a_delayed_bring_leaves_a_later_switcher_choice_alone() {
    let mut s = Stage::new();
    s.bind_switcher();
    s.super_space();
    s.turn();
    let pair = leases(&mut s, 6);
    let msg = message(pair[0].binding, 7, 6);
    s.key(TAB, mods::SUPER);
    s.event(KEY, 0xe3, 0, 0);
    s.letters(&[A]);
    assert!(s.w.d.controls.keys.awaits_answer());
    assert_eq!(ask(&mut s, &pair, &msg, 0), Err(UNAVAILABLE));
    assert!(s.w.d.saved(6).unwrap().minimized);
    s.activate(SWITCHER, 2).unwrap();
    s.turn();
    assert_eq!(s.heard(), [(2, A)]);
}

#[test]
fn bringing_the_current_window_preserves_its_held_keys() {
    let mut s = Stage::window();
    let pair = leases(&mut s, 1);
    let msg = message(pair[0].binding, 7, 1);
    assert!(s.w.d.focused(1));
    s.event(KEY, A, 1, 0);
    ask(&mut s, &pair, &msg, 0).unwrap();
    s.turn();
    s.event(KEY, A, 2, 0);
    s.event(KEY, A, 0, 0);
    assert_eq!(s.got.len(), 3);
    for ((id, key), value) in s.got.iter().zip([1, 2, 0]) {
        assert_eq!((*id, key.code, key.value), (1, A, value));
    }
}

#[test]
fn a_delayed_bring_cannot_take_a_click_on_the_bar() {
    let mut s = Stage::window();
    let pair = leases(&mut s, 6);
    let msg = message(pair[0].binding, 7, 6);
    s.click(900, 1065);
    assert!(s.w.d.controls.keys.awaits_bar());
    assert_eq!(ask(&mut s, &pair, &msg, 0), Err(UNAVAILABLE));
    assert!(s.w.d.saved(6).unwrap().minimized);
    s.letters(&[A]);
    s.activate(PANEL_ID, 2).unwrap();
    s.turn();
    assert_eq!(s.heard(), [(2, A)]);
}
