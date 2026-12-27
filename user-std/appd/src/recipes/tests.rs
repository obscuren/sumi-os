use super::*;
use crate::{Event, Intent, Outcome, Packet, Profile, system};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use sumi_bundle::catalogue::{Location, Origin};
use sumi_proto::{ACCESS_DENIED, app::termination::Reason};

const UID: u32 = 7;

fn start() -> (Session<()>, Profile, Instance, Stamp) {
    let mut session = Session::new(1, UID).unwrap();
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
    (session, profile, i, sender)
}

fn ready(session: &mut Session<()>, i: Instance, sender: Stamp) {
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
}

#[test]
fn the_stamp_must_match_the_ready_instance_in_this_unlocked_session() {
    let (mut session, _, i, sender) = start();
    let app = system::sheet();
    let channel = Some(sumi_abi::HANDLE_KIND_CHANNEL);
    let list = Request::List.encode().unwrap();
    let allowed =
        |s: &Session<()>, i, sender| s.skill_request(i, app, &sender, channel, &list).is_some();
    assert!(!allowed(&session, i, sender));
    session.bind(i, Owner::from(&sender)).unwrap();
    assert!(!allowed(&session, i, sender));
    ready(&mut session, i, sender);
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
    let app_read = Request::AppRead(23, 8, "order-note");
    let encoded = app_read.encode().unwrap();
    assert!(session.skill_request(i, app, &sender, channel, &encoded) == Some(app_read));
    assert!(
        session
            .skill_request(i, None, &sender, channel, &encoded)
            .is_none()
    );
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

#[test]
fn a_recipe_needs_the_ready_owner_exact_lease_and_current_visible_row() {
    let (mut session, profile, i, sender) = start();
    session.bind(i, Owner::from(&sender)).unwrap();
    let target = Target {
        instance: i,
        owner: Owner::from(&sender),
        installation: profile.installation,
        describes: true,
    };
    let row = Row {
        launch: 8,
        title: "irrelevant".into(),
        minimized: false,
        here: true,
    };
    let eligible =
        |s: &Session<()>, target, pair, rows| s.recipe_target(target, (23, 8), [pair], rows);
    let yes = || Ok(vec![row.clone()]);
    assert!(!eligible(&session, target, (23, 8), yes()));
    ready(&mut session, i, sender);
    assert!(eligible(&session, target, (23, 8), yes()));
    assert!(!eligible(&session, target, (24, 8), yes()));
    assert!(!eligible(&session, target, (23, 9), yes()));
    assert!(!eligible(&session, target, (23, 8), Ok(vec![])));
    assert!(!eligible(
        &session,
        target,
        (23, 8),
        Err(sumi_proto::UNAVAILABLE)
    ));
    for changed in [
        Row {
            minimized: true,
            ..row.clone()
        },
        Row {
            here: false,
            ..row.clone()
        },
        Row {
            launch: 9,
            ..row.clone()
        },
    ] {
        assert!(!eligible(&session, target, (23, 8), Ok(vec![changed])));
    }
    for other in [
        Target {
            describes: false,
            ..target
        },
        Target {
            installation: [2; 32],
            ..target
        },
        Target {
            instance: Instance { session: 2, ..i },
            ..target
        },
        Target {
            owner: Owner {
                uid: UID + 1,
                ..target.owner
            },
            ..target
        },
        Target {
            owner: Owner {
                pid: 8,
                ..target.owner
            },
            ..target
        },
    ] {
        assert!(!eligible(&session, other, (23, 8), yes()));
    }

    let _ = session.lock(true);
    assert!(!eligible(&session, target, (23, 8), yes()));
    let _ = session.lock(false);
    let attempt = session.prepare(Reason::Logout).unwrap();
    assert!(!eligible(&session, target, (23, 8), yes()));
    session
        .finish(attempt, crate::termination::Decision::Abort)
        .unwrap();
    assert!(eligible(&session, target, (23, 8), yes()));
    session.reject(i, Outcome::Lost);
    assert!(!eligible(&session, target, (23, 8), yes()));
}

#[test]
fn a_lock_logout_cancel_or_lost_window_during_a_read_discards_the_message() {
    let open = Controls {
        issuer_clear: true,
        ending_clear: true,
        reply_live: true,
        reader_live: true,
    };
    let fetch = |after, visible| {
        let current = Cell::new(open);
        let shown = Cell::new(true);
        let fetched = Cell::new(false);
        let message = checked_reply(
            || current.get(),
            || shown.get(),
            || {
                fetched.set(true);
                current.set(after);
                shown.set(visible);
                Some(Reply::File(b"synthetic".to_vec()))
            },
        );
        assert!(fetched.get());
        message
    };
    let blocked = Controls {
        issuer_clear: false,
        ..open
    };
    assert!(fetch(open, true).is_some());
    assert!(fetch(open, false).is_none());
    for changed in [
        blocked,
        Controls {
            ending_clear: false,
            ..open
        },
        Controls {
            reply_live: false,
            ..open
        },
        Controls {
            reader_live: false,
            ..open
        },
    ] {
        assert!(fetch(changed, true).is_none());
    }
    assert!(checked_reply(|| blocked, || true, || panic!("read during lock")).is_none());
    assert!(checked_reply(|| open, || false, || panic!("read after close")).is_none());

    // The final windowd call can also race the lock.
    let current = Cell::new(open);
    let fetched = Cell::new(false);
    let message = checked_reply(
        || current.get(),
        || {
            if fetched.get() {
                current.set(blocked);
            }
            true
        },
        || {
            fetched.set(true);
            Some(Reply::Names(vec!["order-note".into()]))
        },
    );
    assert!(fetched.get() && message.is_none());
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
    installed: BTreeMap<&'static str, StatReply>,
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
        if !self.installed.is_empty() {
            let node = *self.installed.get(path).ok_or(NOT_FOUND)?;
            return (node.kind == want).then_some(node).ok_or(ACCESS_DENIED);
        }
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

const SHOP: &str = "Shop.app";
const SKILLS: &str = "Shop.app/skills";
const NOTE: &str = "Shop.app/skills/order-note";
const SOURCE: &str = "Shop.app/skills/order-note/SKILL.md";
const APP_READ: Request = Request::AppRead(23, 8, "order-note");
const APP_LIST: Request = Request::AppList(23, 8);

fn shop() -> (Location, Store) {
    let bytes = include_bytes!("../../../../apps/Shop/skills/order-note/SKILL.md");
    let installed = BTreeMap::from([
        (SHOP, stat(kind::DIR, 1)),
        (SKILLS, stat(kind::DIR, 2)),
        (NOTE, stat(kind::DIR, 3)),
        (
            SOURCE,
            StatReply {
                size: bytes.len() as u64,
                ..stat(kind::FILE, 4)
            },
        ),
    ]);
    (
        Location::new(Origin::Home, SHOP).unwrap(),
        Store {
            installed,
            bytes: Some(bytes.to_vec()),
            entries: vec![("order-note".into(), kind::DIR)],
            ..Default::default()
        },
    )
}

#[test]
fn a_running_shop_can_only_return_the_recipe_it_started_with() {
    let (at, mut files) = shop();
    assert!(Bundle::pin(&files, UID, &at, || false).is_none());
    let bundle = Bundle::pin(&files, UID, &at, || true).unwrap();
    assert!(bundle.load(&files, &at, APP_LIST) == Some(Reply::Names(vec!["order-note".into()])));
    assert!(bundle.load(&files, &at, APP_READ) == Some(Reply::File(files.bytes.clone().unwrap())));
    for wrong in [
        Request::List,
        Request::Read("mine"),
        Request::AppRead(23, 8, "other"),
        Request::AppRead(23, 8, "../mine"),
    ] {
        assert!(bundle.load(&files, &at, wrong).is_none());
    }
    assert!(load(&Store::default(), UID, "alice", HOME, APP_READ).is_none());
    for other in [
        Location::new(Origin::System, SHOP).unwrap(),
        Location::new(Origin::Home, "Other.app").unwrap(),
    ] {
        assert!(bundle.load(&files, &other, APP_READ).is_none());
    }
    // Same file id, byte count and time. A re-open alone would miss this.
    files.bytes.as_mut().unwrap()[0] = b'x';
    for request in [APP_LIST, APP_READ] {
        assert!(bundle.load(&files, &at, request).is_none());
    }
    for path in [SHOP, SKILLS, NOTE, SOURCE] {
        let (_, mut changed) = shop();
        changed.installed.get_mut(path).unwrap().file_id += 100;
        assert!(bundle.load(&changed, &at, APP_READ).is_none());
        changed.installed.remove(path);
        assert!(bundle.load(&changed, &at, APP_LIST).is_none());
    }
}

#[test]
fn absent_unowned_linked_or_unreadable_bundle_data_never_produces_a_catalogue() {
    let (at, files) = shop();
    let absent = Store::default().at(SKILLS, Err(NOT_FOUND));
    assert!(Bundle::pin(&absent, UID, &at, || panic!("checked code without recipes")).is_none());
    assert!(absent.opens.borrow().is_empty());
    assert!(Bundle::pin(&files, UID + 1, &at, || true).is_none());
    let system = Location::new(Origin::System, SHOP).unwrap();
    assert!(Bundle::pin(&files, UID, &system, || true).is_none());
    let (_, mut root_owned) = shop();
    for node in root_owned.installed.values_mut() {
        node.uid = 0;
    }
    assert!(Bundle::pin(&root_owned, UID, &system, || true).is_some());
    for path in [SHOP, SKILLS, NOTE, SOURCE] {
        let (_, mut bad) = shop();
        let node = bad.installed[path];
        for invalid in [
            StatReply {
                uid: UID + 1,
                ..node
            },
            StatReply {
                service_id: 9,
                ..node
            },
            StatReply { file_id: 0, ..node },
            StatReply {
                kind: if path == SOURCE {
                    kind::DIR
                } else {
                    kind::FILE
                },
                ..node
            },
        ] {
            bad.installed.insert(path, invalid);
            assert!(Bundle::pin(&bad, UID, &at, || true).is_none());
        }
    }
    // A Kura link can look like a file but cannot be read.
    for bytes in [
        None,
        Some(vec![0]),
        Some(vec![0xff]),
        Some(vec![]),
        Some(vec![1; FILE_MAX + 1]),
    ] {
        let (_, mut bad) = shop();
        bad.installed.get_mut(SOURCE).unwrap().size = bytes.as_ref().map_or(0, |b| b.len() as u64);
        bad.bytes = bytes;
        assert!(Bundle::pin(&bad, UID, &at, || true).is_none());
    }
    let (_, mut bad) = shop();
    bad.entries.push(("order-note".into(), kind::DIR));
    assert!(Bundle::pin(&bad, UID, &at, || panic!("duplicate reached code check")).is_none());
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
