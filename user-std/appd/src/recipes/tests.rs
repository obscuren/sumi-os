use super::*;
use crate::{Event, Intent, Outcome, Packet, Profile, system};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use sumi_proto::{ACCESS_DENIED, app::termination::Reason};

const UID: u32 = 7;

#[test]
fn the_stamp_must_match_the_ready_instance_in_this_unlocked_session() {
    let mut session = Session::new(1, UID).unwrap();
    let app = system::sheet();
    let profile = Profile {
        installation: [1; 32],
        multiple: false,
        document: false,
        background: false,
    };
    let i = session
        .submit(profile, None, Intent::Launch, 1, 100, ())
        .unwrap()
        .instance;
    let sender = Stamp {
        uid: UID,
        pid: 7,
        app: 9,
        ..Default::default()
    };
    let channel = Some(sumi_abi::HANDLE_KIND_CHANNEL);
    let list = Request::List.encode().unwrap();
    let allowed =
        |s: &Session<()>, i, sender| s.skill_request(i, app, &sender, channel, &list).is_some();
    assert!(!allowed(&session, i, sender));
    session.bind(i, Owner::from(&sender)).unwrap();
    assert!(!allowed(&session, i, sender));
    session
        .receive(
            i,
            &sender,
            Packet {
                instance: i,
                request: 0,
                event: Event::Ready(Intent::ALL),
            },
            2,
        )
        .unwrap();
    assert!(allowed(&session, i, sender));
    session.sheet = Some(i);
    assert!(allowed(&session, i, sender));

    // A copy in ~/applications has no sealed identity, even with the same name.
    for other in [None, Some(system::terminal())] {
        assert!(
            session
                .skill_request(i, other, &sender, channel, &list)
                .is_none()
        );
    }
    for from in [
        Stamp { pid: 8, ..sender },
        Stamp { uid: 8, ..sender },
        Stamp { app: 8, ..sender },
    ] {
        assert!(!allowed(&session, i, from));
    }
    for old in [
        Instance { session: 2, ..i },
        Instance {
            serial: i.serial + 1,
            ..i
        },
    ] {
        assert!(!allowed(&session, old, sender));
    }
    for wrong in [None, Some(sumi_abi::HANDLE_KIND_PORT)] {
        assert!(
            session
                .skill_request(i, app, &sender, wrong, &list)
                .is_none()
        );
    }
    assert!(
        session
            .skill_request(i, app, &sender, channel, b"SKL1 ")
            .is_none()
    );
    let read = Request::Read("mine");
    assert!(session.skill_request(i, app, &sender, channel, &read.encode().unwrap()) == Some(read));

    let _ = session.lock(true);
    assert!(!allowed(&session, i, sender));
    let _ = session.lock(false);
    assert!(allowed(&session, i, sender));
    let attempt = session.prepare(Reason::Logout).unwrap();
    assert!(!allowed(&session, i, sender));
    session
        .finish(attempt, crate::termination::Decision::Abort)
        .unwrap();
    assert!(allowed(&session, i, sender));
    session.reject(i, Outcome::Lost);
    assert!(!allowed(&session, i, sender));
}

const HOME: &str = "/home/alice";
const DIR: &str = "/home/alice/.config/sumi/skills";
const FILE: &str = "/home/alice/.config/sumi/skills/mine/SKILL.md";
const MINE: Request = Request::Read("mine");

fn stat(kind: u32, file_id: u64) -> StatReply {
    StatReply {
        uid: UID,
        service_id: 3,
        file_id,
        kind,
        ..Default::default()
    }
}

// Every allowed path and lookup has to appear in the script. Keep the
// opened node distinct from the node that now has the name.
#[derive(Default)]
struct Store {
    opens: RefCell<VecDeque<(&'static str, Result<StatReply, Status>)>>,
    bytes: Option<Vec<u8>>,
    entries: Vec<(String, u32)>,
    visited: Cell<usize>,
    incomplete: bool,
}

impl Store {
    fn new() -> Self {
        Self::default().at(HOME, Ok(stat(kind::DIR, 1)))
    }
    fn at(mut self, path: &'static str, reply: Result<StatReply, Status>) -> Self {
        self.opens.get_mut().push_back((path, reply));
        self
    }
    fn list(&self) -> Option<Reply> {
        load(self, UID, "alice", HOME, Request::List)
    }
    fn read_mine(&self) -> Option<Reply> {
        load(self, UID, "alice", HOME, MINE)
    }
}

impl Files for Store {
    type Node = StatReply;
    fn open(&self, path: &str, want: u32) -> Result<StatReply, Status> {
        let (expected, reply) = self
            .opens
            .borrow_mut()
            .pop_front()
            .expect("unexpected open");
        assert_eq!(path, expected);
        assert_eq!(
            want,
            if path.ends_with("SKILL.md") {
                kind::FILE
            } else {
                kind::DIR
            }
        );
        reply
    }
    fn stat(&self, node: &StatReply) -> Option<StatReply> {
        Some(*node)
    }
    fn read(&self, file: &StatReply, out: &mut [u8]) -> Option<usize> {
        assert_eq!(file.kind, kind::FILE);
        assert_eq!(out.len(), file.size as usize + 1);
        assert!(out.len() <= FILE_MAX + 1);
        let b = self.bytes.as_ref()?;
        out[..b.len()].copy_from_slice(b);
        Some(b.len())
    }
    fn each(&self, dir: &StatReply, visit: &mut dyn FnMut(&str, u32) -> bool) -> Option<()> {
        assert_eq!(dir.kind, kind::DIR);
        for (name, kind) in &self.entries {
            self.visited.set(self.visited.get() + 1);
            if !visit(name, *kind) {
                return Some(());
            }
        }
        (!self.incomplete).then_some(())
    }
}

#[test]
fn neither_a_skill_name_nor_an_account_may_redirect_the_open() {
    let no_files = Store::default();
    for user in ["", "..", "a/b", "a\\b", "a\0", &"a".repeat(33)] {
        assert!(load(&no_files, UID, user, &format!("/home/{user}"), MINE).is_none());
    }
    for home in [
        "/tmp/alice",
        "/home/bob",
        "/home/alice/",
        "/home/alice/../bob",
    ] {
        assert!(load(&no_files, UID, "alice", home, MINE).is_none());
    }
    for name in [
        "", ".", "..", "a/b", "../mine", "mine/", "a--b", "mine\0", "é",
    ] {
        assert!(load(&no_files, UID, "alice", HOME, Request::Read(name)).is_none());
    }
    // Even a readable home and file must belong to the signed-in user.
    assert!(load(&Store::new(), UID + 1, "alice", HOME, MINE).is_none());
}

#[test]
fn a_missing_folder_is_empty_but_a_failed_or_replaced_listing_is_not() {
    assert!(Store::new().at(DIR, Err(NOT_FOUND)).list() == Some(Reply::Names(vec![])));
    assert!(Store::new().at(DIR, Err(ACCESS_DENIED)).list().is_none());
    assert!(Store::default().at(HOME, Err(NOT_FOUND)).list().is_none());
    let dir = stat(kind::DIR, 2);
    let unavailable = [
        StatReply { uid: 9, ..dir },
        StatReply { file_id: 0, ..dir },
        StatReply {
            service_id: 0,
            ..dir
        },
        StatReply {
            kind: kind::FILE,
            ..dir
        },
    ];
    for bad in unavailable {
        assert!(Store::new().at(DIR, Ok(bad)).list().is_none());
    }
    let changed = Store::new()
        .at(DIR, Ok(dir))
        .at(DIR, Ok(stat(kind::DIR, 3)));
    assert!(changed.list().is_none());
    let mut broken = Store::new().at(DIR, Ok(dir));
    broken.entries.push(("mine".into(), kind::DIR));
    broken.incomplete = true;
    assert!(broken.list().is_none());
}

#[test]
fn only_a_complete_bounded_list_of_distinct_folders_is_returned() {
    let dir = stat(kind::DIR, 2);
    let entries: Vec<_> = (0..MAX).map(|i| (format!("n{i:02}"), kind::DIR)).collect();
    let mut good = Store::new().at(DIR, Ok(dir)).at(DIR, Ok(dir));
    good.entries = entries.iter().rev().cloned().collect();
    let names = entries.iter().map(|(name, _)| name.clone()).collect();
    assert!(good.list() == Some(Reply::Names(names)));

    for (name, kind) in [("n00", kind::DIR), ("..", kind::DIR), ("n", kind::FILE)] {
        let mut bad = Store::new().at(DIR, Ok(dir));
        bad.entries = vec![entries[0].clone(), (name.into(), kind), entries[1].clone()];
        assert!(bad.list().is_none());
        assert_eq!(bad.visited.get(), 2);
    }
    let mut large = Store::new().at(DIR, Ok(dir));
    large.entries = entries;
    large
        .entries
        .extend([("more".into(), kind::DIR), ("last".into(), kind::DIR)]);
    assert!(large.list().is_none());
    assert_eq!(large.visited.get(), MAX + 1);
}

#[test]
fn read_only_an_owned_real_file_and_require_the_exact_bytes() {
    let file = StatReply {
        size: 3,
        ..stat(kind::FILE, 4)
    };
    for bad in [
        StatReply {
            uid: UID + 1,
            ..file
        },
        StatReply {
            kind: kind::DIR,
            ..file
        },
        StatReply { file_id: 0, ..file },
        StatReply {
            service_id: 0,
            ..file
        },
        StatReply {
            service_id: 4,
            ..file
        },
        StatReply {
            size: FILE_MAX as u64 + 1,
            ..file
        },
        StatReply {
            size: u64::MAX,
            ..file
        },
    ] {
        assert!(Store::new().at(FILE, Ok(bad)).read_mine().is_none());
    }
    for failure in [NOT_FOUND, ACCESS_DENIED, sumi_proto::NOT_DIR] {
        assert!(Store::new().at(FILE, Err(failure)).read_mine().is_none());
    }
    // A link in Kura looks like a file but refuses a read.
    for data in [None, Some(vec![1; 2]), Some(vec![1; 4])] {
        let mut bad = Store::new().at(FILE, Ok(file));
        bad.bytes = data;
        assert!(bad.read_mine().is_none());
    }
    let largest = StatReply {
        size: FILE_MAX as u64,
        ..file
    };
    let mut good = Store::new().at(FILE, Ok(largest)).at(FILE, Ok(largest));
    let bytes = [vec![b'a'; FILE_MAX - 1], vec![b'\n']].concat();
    good.bytes = Some(bytes.clone());
    assert!(good.read_mine() == Some(Reply::File(bytes)));
    assert!(good.opens.borrow().is_empty());
}

#[test]
fn replacing_or_removing_the_file_during_a_read_discards_the_reply() {
    let file = StatReply {
        size: 3,
        ..stat(kind::FILE, 4)
    };
    for now in [
        Err(NOT_FOUND),
        Ok(StatReply { file_id: 5, ..file }),
        Ok(StatReply {
            mtime_ns: 7,
            ..file
        }),
        Ok(StatReply { uid: 9, ..file }),
        Ok(StatReply { size: 2, ..file }),
    ] {
        let mut files = Store::new().at(FILE, Ok(file)).at(FILE, now);
        files.bytes = Some(b"old".to_vec());
        assert!(files.read_mine().is_none());
    }
}
