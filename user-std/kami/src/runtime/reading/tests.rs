//! A scripted desktop: `Desk` keeps what it was asked, and answers when a test says so.
use super::super::describing::{Asked, Describing, Shown, Target};
use super::*;
use std::panic::{AssertUnwindSafe, catch_unwind};
use sumi_exchange::semantics::{Node, PART, Role, Spot, TOTAL};

mod keyed;

const S: u64 = 1_000_000_000;
const SESSION: u64 = 3;
type Log = Rc<RefCell<Vec<String>>>;

#[derive(Default)]
struct Desk {
    reader: Reader,
    asked: RefCell<Vec<Message>>,
    /// What it has sent and the app has not read.
    unread: RefCell<VecDeque<Message>>,
    /// Its channel takes nothing.
    full: bool,
    now: u64,
    log: Log,
}
impl Desk {
    fn turn(&self) {
        self.turn_on(SESSION)
    }
    fn turn_on(&self, session: u64) {
        let send = |m: &Message| {
            // As it goes over the channel.
            assert_eq!(Message::decode(&m.encode().unwrap()).as_ref(), Ok(m));
            if !self.full {
                self.asked.borrow_mut().push(m.clone())
            }
            !self.full
        };
        let desktop = Desktop {
            session,
            send: &send,
            unread: &|| !self.unread.borrow().is_empty(),
        };
        self.reader.turn(self.now, Some(desktop))
    }
    /// The run loop, until it would wait.
    fn run(&self) {
        for _ in 0..100 {
            if self.reader.deadline(false) > self.now {
                return;
            }
            self.turn()
        }
        panic!("it never waits")
    }
    /// What it was asked since the last time.
    fn asked(&self) -> Vec<Message> {
        self.run();
        self.asked.take()
    }
    fn say(&self, m: Message) {
        self.reader.receive(m);
        self.run()
    }
    /// A round of the loop that finds a message in the channel, if there is one.
    fn round(&self) {
        self.turn();
        let message = self.unread.borrow_mut().pop_front();
        if let Some(message) = message {
            self.reader.receive(message)
        }
    }
    fn windows(&self, name: &'static str) {
        let log = self.log.clone();
        self.reader.windows(move |rows| {
            let rows = rows.map(|rows| rows.into_iter().map(|r| r.title).collect::<Vec<_>>());
            log.borrow_mut().push(format!("{name} {rows:?}"))
        })
    }
    fn read(&self, window: u64) {
        let log = self.log.clone();
        self.reader.read(&row(window), move |found| {
            let found = found.map(|s| (s.surface.window, s.nodes.len()));
            log.borrow_mut().push(format!("{window} {found:?}"))
        })
    }
    fn told(&self) -> Vec<String> {
        self.log.take()
    }
}
fn row(window: u64) -> WindowRow {
    WindowRow {
        window,
        title: format!("Order {window}"),
        app: "Shop".into(),
        here: true,
        describes: true,
        generation: window + 100,
        ..WindowRow::default()
    }
}
fn surface(window: u64) -> Surface {
    Surface {
        session: SESSION,
        generation: window + 100,
        window,
    }
}
fn parts(surface: Surface, revision: u64, rows: u64) -> Vec<Vec<u8>> {
    snapshot(surface, revision, rows).parts().unwrap()
}
fn snapshot(surface: Surface, revision: u64, rows: u64) -> Snapshot {
    let mut s = Snapshot::new(surface, revision);
    s.nodes = vec![Node::new(1, None, Role::Group)];
    s.nodes.extend((2..2 + rows).map(|id| Node {
        label: "x".repeat(1_000),
        ..Node::new(id, Some(1), Role::Row)
    }));
    s
}
fn offering(surface: Surface, rows: u64) -> Vec<Vec<u8>> {
    let (parts, offered) = snapshot(surface, 7, rows).parts_with_pointing().unwrap();
    assert!(offered);
    parts
}

#[test]
fn the_list_comes_as_the_desktop_gave_it() {
    let desk = Desk::default();
    let got = Rc::new(RefCell::new(None));
    let out = got.clone();
    desk.reader
        .windows(move |rows| *out.borrow_mut() = Some(rows));
    assert_eq!(desk.asked(), [Message::Windows(1)]);
    assert!(got.borrow().is_none());
    desk.say(Message::WindowRows(1, vec![row(4), row(9)]));
    assert_eq!(got.take(), Some(Ok(vec![row(4), row(9)])));
}
#[test]
fn parts_become_one_description() {
    let desk = Desk::default();
    let got = Rc::new(RefCell::new(None));
    let out = got.clone();
    desk.reader
        .read(&row(4), move |found| *out.borrow_mut() = Some(found));
    let parts = parts(surface(4), 7, 120);
    assert!(parts.len() > 2);
    for (n, part) in parts.iter().enumerate() {
        // The next one is asked for when this one is there.
        assert_eq!(desk.asked(), [Message::Read(1, 4, n as u16)]);
        assert!(got.borrow().is_none());
        desk.say(Message::ReadPart(1, part.clone()));
    }
    let found = got.take().unwrap().unwrap();
    assert_eq!((found.surface, found.revision), (surface(4), 7));
    assert_eq!(found.nodes.len(), 121);
    assert_eq!(desk.asked(), []);
    assert_eq!(desk.reader.deadline(false), u64::MAX);
}
#[test]
fn parts_of_another_window_are_refused() {
    let good = parts(surface(4), 7, 120);
    let other = |surface| parts(surface, 7, 120);
    let elsewhere = [
        surface(9),
        Surface {
            generation: 105,
            ..surface(4)
        },
        Surface {
            session: SESSION + 1,
            ..surface(4)
        },
    ];
    // Refused as the first part, and also after a good one.
    for wrong in elsewhere {
        for before in [0, 1] {
            let desk = Desk::default();
            desk.read(4);
            desk.run();
            for part in &good[..before] {
                desk.say(Message::ReadPart(1, part.clone()))
            }
            desk.say(Message::ReadPart(1, other(wrong)[before].clone()));
            assert_eq!(desk.told(), ["4 Err(Bad)"]);
            // Nothing is left of it: the rest does not become a description any more.
            desk.asked();
            for part in &good {
                desk.say(Message::ReadPart(1, part.clone()))
            }
            assert_eq!((desk.asked(), desk.told()), (vec![], vec![]));
        }
    }
}
#[test]
fn what_is_no_part_of_this_description_is_refused() {
    let good = parts(surface(4), 7, 120);
    let mut long = good[1].clone();
    long.resize(PART + 1, 0);
    let wrong = [
        good[0].clone(),
        good[2].clone(),
        parts(surface(4), 8, 120)[1].clone(),
        good[1][..good[1].len() - 1].to_vec(),
        long,
        vec![1],
    ];
    for wrong in wrong {
        let desk = Desk::default();
        desk.read(4);
        desk.run();
        desk.say(Message::ReadPart(1, good[0].clone()));
        desk.say(Message::ReadPart(1, wrong));
        assert_eq!(desk.told(), ["4 Err(Bad)"]);
    }
    // One that nobody asked for, right after the one before it, and a list in place of a part.
    for wrong in [
        Message::ReadPart(1, good[1].clone()),
        Message::WindowRows(1, vec![row(4)]),
    ] {
        let desk = Desk::default();
        desk.read(4);
        desk.run();
        desk.reader.receive(Message::ReadPart(1, good[0].clone()));
        desk.say(wrong);
        assert_eq!(desk.told(), ["4 Err(Bad)"]);
    }
    let desk = Desk::default();
    desk.windows("list");
    desk.run();
    desk.say(Message::ReadPart(1, good[0].clone()));
    assert_eq!(desk.told(), ["list Err(Bad)"]);
}
#[test]
fn what_comes_after_the_end_changes_nothing() {
    let desk = Desk::default();
    let (first, second) = (parts(surface(4), 7, 1), parts(surface(4), 8, 2));
    desk.read(4);
    desk.read(4);
    assert_eq!(desk.asked(), [Message::Read(1, 4, 0)]);
    desk.say(Message::ReadPart(1, first[0].clone()));
    assert_eq!(desk.told(), ["4 Ok((4, 2))"]);
    // The second read of the same window is under way, and this is still for the first.
    desk.say(Message::ReadPart(1, first[0].clone()));
    desk.say(Message::ReadFailed(1, ReadError::Gone));
    assert!(desk.told().is_empty());
    assert_eq!(desk.asked(), [Message::Read(2, 4, 0)]);
    desk.say(Message::ReadPart(2, second[0].clone()));
    assert_eq!(desk.told(), ["4 Ok((4, 3))"]);
    // Nor does it matter if nothing is under way.
    desk.say(Message::ReadPart(2, second[0].clone()));
    assert!(desk.told().is_empty());
}
#[test]
fn requests_go_one_after_another() {
    let desk = Desk::default();
    desk.windows("list");
    desk.read(4);
    desk.read(9);
    assert_eq!(desk.asked(), [Message::Windows(1)]);
    desk.say(Message::WindowRows(1, vec![row(4), row(9)]));
    assert_eq!(desk.told(), [r#"list Ok(["Order 4", "Order 9"])"#]);
    assert_eq!(desk.asked(), [Message::Read(2, 4, 0)]);
    // One that fails does not hold up the next.
    desk.say(Message::ReadFailed(2, ReadError::Gone));
    assert_eq!(desk.asked(), [Message::Read(3, 9, 0)]);
    desk.say(Message::ReadPart(3, parts(surface(9), 1, 1)[0].clone()));
    assert_eq!(desk.told(), ["4 Err(Gone)", "9 Ok((9, 2))"]);
}
#[test]
fn a_refusal_reaches_the_app() {
    use ReadError::*;
    for why in [Denied, Gone, NotDescribed, NoAnswer, NotNow, Bad, Busy] {
        let desk = Desk::default();
        desk.windows("list");
        desk.read(4);
        desk.run();
        desk.say(Message::ReadFailed(1, why));
        // Also in the middle of a description.
        desk.say(Message::ReadPart(2, parts(surface(4), 7, 120)[0].clone()));
        desk.say(Message::ReadFailed(2, why));
        let expected = [format!("list Err({why:?})"), format!("4 Err({why:?})")];
        assert_eq!(desk.told(), expected);
    }
}
#[test]
fn an_answer_that_never_comes_ends() {
    let mut desk = Desk {
        now: S,
        ..Desk::default()
    };
    desk.windows("list");
    desk.run();
    assert_eq!(desk.reader.deadline(false), 4 * S);
    desk.now = 2 * S;
    desk.read(4);
    desk.run();
    desk.now = 4 * S - 1;
    desk.run();
    assert!(desk.told().is_empty());
    desk.now = 4 * S;
    desk.run();
    assert_eq!(desk.told(), ["list Err(NoAnswer)"]);
    // The next one goes out now. Its time began when it was called, and its parts do not make it
    // longer.
    assert_eq!(desk.asked(), [Message::Windows(1), Message::Read(2, 4, 0)]);
    let parts = parts(surface(4), 7, 120);
    assert_eq!(desk.reader.deadline(false), 5 * S);
    desk.say(Message::ReadPart(2, parts[0].clone()));
    assert_eq!(desk.reader.deadline(false), 5 * S);
    // The answer to the first comes after all, and is for nobody.
    desk.say(Message::WindowRows(1, vec![row(4)]));
    assert!(desk.told().is_empty());
    desk.now = 5 * S;
    desk.run();
    assert_eq!(desk.told(), ["4 Err(NoAnswer)"]);
    for part in &parts[1..] {
        desk.say(Message::ReadPart(2, part.clone()))
    }
    assert!(desk.told().is_empty());
    assert_eq!(desk.reader.deadline(false), u64::MAX);
    // A desktop that takes no message does not answer either.
    desk.full = true;
    desk.read(4);
    desk.run();
    assert_eq!(desk.told(), ["4 Err(NoAnswer)"]);
}
/// The app was busy on its UI thread for longer than a request may take.
#[test]
fn an_answer_that_lies_there_is_not_too_late() {
    // As much as a channel holds, with the answer at the end.
    let mut desk = Desk::default();
    desk.windows("list");
    desk.read(4);
    desk.run();
    desk.now = 10 * S;
    let mut unread = VecDeque::from(vec![Message::Describe(7, 4, 0); 63]);
    unread.push_back(Message::WindowRows(1, vec![row(4)]));
    desk.unread = RefCell::new(unread);
    for _ in 0..64 {
        assert!(desk.told().is_empty());
        assert!(desk.reader.deadline(false) <= desk.now);
        desk.round()
    }
    // The desktop was never asked for the second one, so there can be no answer to it.
    desk.run();
    assert_eq!(desk.told(), [r#"list Ok(["Order 4"])"#, "4 Err(NoAnswer)"]);
    assert_eq!(desk.asked(), [Message::Windows(1)]);

    // A part that lies there does not give time for the next one.
    let mut desk = Desk::default();
    desk.read(4);
    desk.run();
    desk.now = 10 * S;
    let first = parts(surface(4), 7, 120).swap_remove(0);
    desk.unread
        .borrow_mut()
        .extend([Message::ReadPart(1, first), Message::Describe(7, 4, 0)]);
    desk.round();
    assert!(desk.told().is_empty());
    desk.run();
    assert_eq!(desk.told(), ["4 Err(NoAnswer)"]);
    assert_eq!(desk.asked(), [Message::Read(1, 4, 0)]);
}
#[test]
fn a_desktop_that_keeps_sending_does_not_hold_up_the_end() {
    let mut desk = Desk::default();
    desk.windows("list");
    desk.run();
    desk.now = 3 * S;
    let mut rounds = 0;
    while desk.log.borrow().is_empty() {
        desk.unread
            .borrow_mut()
            .push_back(Message::Describe(7, 4, 0));
        desk.round();
        rounds += 1;
        assert!(rounds < 1_000);
    }
    assert_eq!(desk.told(), ["list Err(NoAnswer)"]);
}
#[test]
fn a_program_without_a_broker_is_denied() {
    let desk = Desk::default();
    desk.windows("list");
    desk.read(4);
    // Not within the call: the app may hold something then that its callback wants.
    assert!(desk.told().is_empty());
    for _ in 0..3 {
        assert_eq!(desk.reader.deadline(false), 0);
        desk.reader.turn(0, None);
    }
    assert_eq!(desk.told(), ["list Err(Denied)", "4 Err(Denied)"]);
    assert_eq!(desk.reader.deadline(false), u64::MAX);
    // If the connection ends later, one that was asked for gets no answer.
    desk.windows("list");
    desk.read(4);
    desk.run();
    for _ in 0..3 {
        desk.reader.turn(0, None);
    }
    assert_eq!(desk.told(), ["list Err(NoAnswer)", "4 Err(Denied)"]);
    // Also if it ends between two parts.
    desk.read(4);
    desk.run();
    let first = parts(surface(4), 7, 120).swap_remove(0);
    desk.reader.receive(Message::ReadPart(5, first));
    desk.reader.turn(0, None);
    assert_eq!(desk.told(), ["4 Err(NoAnswer)"]);
}
#[test]
fn a_closed_window_gets_no_answer() {
    /// Asks again when it is dropped, as whatever the app put in a callback could.
    struct Asks(Reader, Log);
    impl Drop for Asks {
        fn drop(&mut self) {
            self.1.borrow_mut().push("dropped".into());
            self.0.windows(|_| panic!("called"))
        }
    }
    let desk = Desk::default();
    desk.windows("list");
    desk.windows("waits");
    let asks = Asks(desk.reader.clone(), desk.log.clone());
    desk.reader.read(&row(4), move |_| drop(asks));
    desk.run();
    // One of them has its answer, and it was not told yet.
    desk.reader.receive(Message::WindowRows(1, vec![]));
    desk.reader.close();
    assert_eq!(desk.told(), ["dropped"]);
    assert_eq!(desk.reader.deadline(false), u64::MAX);
    desk.turn();
    desk.say(Message::WindowRows(2, vec![]));
    // Nor does one that is asked for later.
    desk.windows("late");
    let asks = Asks(desk.reader.clone(), desk.log.clone());
    desk.reader.windows(move |_| drop(asks));
    assert_eq!(desk.told(), ["dropped"]);
    desk.turn();
    assert!(desk.told().is_empty());
    assert_eq!(*desk.asked.borrow(), [Message::Windows(1)]);
}
#[test]
fn no_more_than_eight_wait() {
    let desk = Desk::default();
    for window in 1..=10 {
        desk.read(window)
    }
    // Not within the call, see above.
    assert!(desk.told().is_empty());
    desk.run();
    // Those that were refused do not wait for the others.
    assert_eq!(desk.told(), ["9 Err(Busy)", "10 Err(Busy)"]);
    // One that is under way counts too.
    desk.read(11);
    desk.run();
    assert_eq!(desk.told(), ["11 Err(Busy)"]);
    desk.say(Message::ReadFailed(1, ReadError::Gone));
    desk.read(12);
    desk.run();
    assert_eq!(desk.told(), ["1 Err(Gone)"]);
}
#[test]
fn a_callback_may_ask_again_or_close_the_window() {
    let desk = Desk::default();
    let (next, log) = (desk.reader.clone(), desk.log.clone());
    desk.reader.windows(move |rows| {
        let first = &rows.unwrap()[0];
        next.windows(|_| ());
        next.read(first, move |found| {
            log.borrow_mut().push(format!("{:?}", found.is_ok()));
        })
    });
    desk.run();
    desk.say(Message::WindowRows(1, vec![row(4)]));
    desk.say(Message::WindowRows(2, vec![]));
    let asked = [
        Message::Windows(1),
        Message::Windows(2),
        Message::Read(3, 4, 0),
    ];
    assert_eq!(desk.asked(), asked);
    desk.say(Message::ReadPart(3, parts(surface(4), 1, 1)[0].clone()));
    assert_eq!(desk.told(), ["true"]);
    let reader = desk.reader.clone();
    desk.reader.windows(move |_| reader.close());
    desk.windows("list");
    desk.run();
    desk.reader.receive(Message::WindowRows(4, vec![]));
    desk.turn();
    desk.turn();
    assert!(desk.told().is_empty());
}
#[test]
fn a_panic_in_a_callback_leaves_the_line_as_it_was() {
    let desk = Desk::default();
    desk.reader.windows(|_| panic!("a mistake of the app"));
    desk.read(4);
    desk.run();
    desk.reader.receive(Message::WindowRows(1, vec![]));
    assert!(catch_unwind(AssertUnwindSafe(|| desk.turn())).is_err());
    desk.run();
    desk.say(Message::ReadPart(2, parts(surface(4), 1, 1)[0].clone()));
    assert_eq!(desk.told(), ["4 Ok((4, 2))"]);
}
#[test]
fn a_callback_that_always_asks_again_leaves_room_for_the_rest() {
    fn ask(reader: &Reader, calls: Rc<Cell<u32>>) {
        let next = reader.clone();
        reader.windows(move |_| {
            calls.set(calls.get() + 1);
            ask(&next, calls)
        })
    }
    let (reader, calls) = (Reader::default(), Rc::new(Cell::new(0)));
    ask(&reader, calls.clone());
    // One in each round, and the loop does not wait in between.
    for n in 1..=5 {
        reader.turn(0, None);
        assert_eq!((calls.get(), reader.deadline(false)), (n, 0));
    }
}
#[test]
fn the_loop_looks_again_after_a_callback() {
    // It can have answered whether the window may close, and nothing else wakes the loop then.
    let desk = Desk::default();
    desk.windows("list");
    desk.run();
    desk.reader.receive(Message::WindowRows(1, vec![]));
    assert_eq!(desk.reader.deadline(false), 0);
    desk.turn();
    assert_eq!(desk.told(), ["list Ok([])"]);
    assert_eq!(desk.reader.deadline(false), 0);
    desk.turn();
    assert_eq!(desk.reader.deadline(false), u64::MAX);
}
#[test]
fn an_app_that_is_ready_to_end_waits() {
    // The loop gives it no turns then, so it must not be woken for one either.
    let desk = Desk::default();
    desk.windows("list");
    assert_eq!(desk.reader.deadline(true), u64::MAX);
    desk.run();
    assert_eq!(desk.reader.deadline(true), u64::MAX);
    desk.reader.receive(Message::WindowRows(1, vec![]));
    assert_eq!(desk.reader.deadline(true), u64::MAX);
    assert!(desk.told().is_empty());
    // The session goes on after all.
    desk.run();
    assert_eq!(desk.told(), ["list Ok([])"]);
}
/// The desktop asks the app about its own window while the app reads that same window.
#[test]
fn an_app_can_read_its_own_window() {
    let desk = Desk::default();
    let mut describing = Describing::default();
    let mut scene = Scene::new(|_| {
        let line = |n| Button::new(format!("{n} {}", "x".repeat(200)), || {});
        Column::new((0..600).map(line).collect::<Vec<_>>())
    });
    let mut answer = |serial, part| {
        let shown = Shown {
            size: Some((400, 300, 1)),
            on_desk: true,
        };
        let window = Target::new(&mut scene, SESSION, (104, 4), shown);
        let asked = Asked {
            serial,
            window: 4,
            part,
        };
        match describing.answer(asked, [window], false, 0) {
            Message::Described(_, part) => part,
            other => panic!("{other:?}"),
        }
    };
    desk.read(4);
    let mut bytes = 0;
    while let [Message::Read(serial, 4, part)] = desk.asked()[..] {
        // The desktop has a serial of its own for the app.
        let answer = answer(serial + 50, part);
        bytes += answer.len();
        assert!(bytes < TOTAL);
        desk.say(Message::ReadPart(serial, answer))
    }
    assert!(bytes > PART);
    assert_eq!(desk.told(), ["4 Ok((4, 602))"]);
    desk.light(4, 1, false);
    assert_eq!(desk.asked(), [Message::Light(4, 1, false)]);
    // What is for `describing` is nothing for the reader.
    desk.read(4);
    desk.run();
    desk.say(Message::Describe(3, 4, 0));
    assert!(desk.told().is_empty());
}
fn question() -> Query {
    Query {
        table: 3,
        first: 2,
        keep: true,
        ..Query::default()
    }
}
/// All rows of a table that has so many.
fn found(rows: u64) -> Found {
    let row = |n| find::Cell {
        text: format!("{n}{}", "x".repeat(1_000)),
        amount: None,
    };
    Found {
        all: rows,
        matching: rows,
        walked: rows,
        complete: true,
        kept: true,
        columns: vec![find::FoundColumn {
            name: "Order".into(),
            worth: None,
        }],
        rows: (0..rows).map(|n| vec![row(n)]).collect(),
        ..Found::default()
    }
}
impl Desk {
    fn find(&self, window: u64, q: Query) {
        let log = self.log.clone();
        self.reader.find(&row(window), q.clone(), move |found| {
            let said = found.map(|answer| answer.map(|f| (f.matching, f.page(&q).len())));
            log.borrow_mut().push(format!("find {said:?}"))
        })
    }
}
#[test]
fn a_question_goes_along_with_each_part() {
    let desk = Desk::default();
    desk.find(4, question());
    let parts = find::parts(&Ok(found(120))).unwrap();
    assert!(parts.len() > 2);
    for (n, part) in parts.iter().enumerate() {
        assert_eq!(desk.asked(), [Message::Seek(1, 4, n as u16, question())]);
        assert!(desk.told().is_empty());
        desk.say(Message::SeekPart(1, part.clone()));
    }
    assert_eq!(desk.told(), ["find Ok(Ok((120, 2)))"]);
    // A refusal by the app is an answer, and one by the desktop is not.
    desk.find(4, question());
    desk.run();
    let refused = find::parts(&Err(Refused::Changed)).unwrap().remove(0);
    desk.say(Message::SeekPart(2, refused));
    desk.find(4, question());
    desk.run();
    desk.say(Message::ReadFailed(3, ReadError::Gone));
    assert_eq!(desk.told(), ["find Ok(Err(Changed))", "find Err(Gone)"]);
}
#[test]
fn an_answer_to_another_question_is_refused() {
    let whole = |found| find::parts(&Ok(found)).unwrap().remove(0);
    let page = Query {
        keep: false,
        ..question()
    };
    let desk = Desk::default();
    let part = parts(surface(4), 7, 1).remove(0);
    let refused = |why| find::parts(&Err(why)).unwrap().remove(0);
    let bad = [
        // More than was asked for.
        (page, Message::SeekPart(1, whole(found(3)))),
        // Nonsense, a description, and a list.
        (question(), Message::SeekPart(2, vec![1, 2, 3])),
        (question(), Message::ReadPart(3, part)),
        (question(), Message::WindowRows(4, vec![row(4)])),
        // A refusal of what was not asked.
        (
            question(),
            Message::SeekPart(5, refused(Refused::NoWorth(9))),
        ),
        (
            question(),
            Message::SeekPart(6, refused(Refused::TooManyGroups)),
        ),
    ];
    for (q, answer) in bad {
        desk.find(4, q);
        desk.run();
        desk.say(answer);
        assert_eq!(desk.told(), ["find Err(Bad)"]);
        desk.asked();
    }
    // Nor are rows an answer to a look.
    desk.read(4);
    desk.run();
    desk.say(Message::SeekPart(7, whole(found(3))));
    assert_eq!(desk.told(), ["4 Err(Bad)"]);
}
#[test]
fn a_question_that_breaks_a_rule_is_not_sent() {
    let desk = Desk::default();
    let q = Query {
        table: 0,
        ..question()
    };
    desk.find(4, q);
    assert!(desk.told().is_empty());
    assert!(desk.asked().is_empty());
    assert_eq!(desk.told(), ["find Ok(Err(NoColumn(0)))"]);
    desk.reader.close();
    desk.find(4, Query::default());
    desk.run();
    assert!(desk.told().is_empty());
}
/// The app has 3 seconds for the first part and the desktop 1 more, which is later than a look may take.
#[test]
fn a_search_has_more_time_than_a_look() {
    let mut desk = Desk {
        now: S,
        ..Desk::default()
    };
    desk.find(4, question());
    desk.read(4);
    desk.find(9, question());
    desk.run();
    desk.now = 5 * S;
    desk.run();
    assert!(desk.told().is_empty());
    assert_eq!(desk.reader.deadline(false), 6 * S);
    // What waits behind it still has its own time then.
    desk.now = 6 * S;
    desk.run();
    assert_eq!(desk.told(), ["find Err(NoAnswer)"]);
    assert_eq!(desk.reader.deadline(false), 9 * S);
    desk.say(Message::ReadPart(2, parts(surface(4), 1, 1).remove(0)));
    assert_eq!(desk.told(), ["4 Ok((4, 2))"]);
    assert_eq!(desk.reader.deadline(false), 11 * S);
    desk.now = 11 * S;
    desk.run();
    // A look alone has 3 seconds, as ever.
    desk.read(4);
    desk.run();
    assert_eq!(desk.reader.deadline(false), 14 * S);
}

fn marks(numbers: impl IntoIterator<Item = u16>) -> Vec<Mark> {
    let mark = |number| Mark {
        number,
        spot: Spot {
            node: 6,
            key: Some(number.into()),
        },
    };
    numbers.into_iter().map(mark).collect()
}
impl Desk {
    /// Get support through a complete read, including the desktop's copy of the offer.
    fn support(&self, window: u64) {
        self.read(window);
        let [Message::Read(serial, asked, 0)] = self.asked()[..] else {
            panic!("expected a read");
        };
        assert_eq!(asked, window);
        self.say(Message::ReadPart(
            serial,
            offering(surface(window), 1).remove(0),
        ));
        assert_eq!(self.told(), [format!("{window} Ok(({window}, 2))")]);
    }
    fn unsupported(&self, window: &WindowRow) {
        let log = self.log.clone();
        self.reader.point(window, marks([1]), move |there| {
            log.borrow_mut().push(format!("point {there:?}"))
        });
        self.reader.light(window, 1, true);
        assert!(self.told().is_empty());
        assert_eq!(self.asked(), []);
        assert_eq!(self.told(), ["point Err(NotDescribed)"]);
    }
    fn point(&self, window: u64, marks: Vec<Mark>) {
        let log = self.log.clone();
        self.reader.point(&row(window), marks, move |there| {
            log.borrow_mut().push(format!("point {there:?}"))
        })
    }
    fn light(&self, window: u64, number: u16, bring: bool) {
        self.reader.light(&row(window), number, bring)
    }
    /// There is no answer to the request that is under way.
    fn end_first(&self) {
        let serial = self.reader.0.borrow().requests[0].serial;
        self.say(Message::ReadFailed(serial, ReadError::Gone))
    }
}
#[test]
fn pointing_needs_a_complete_checked_read_of_this_window() {
    let desk = Desk::default();
    desk.unsupported(&row(4));
    desk.support(4);
    desk.unsupported(&row(9));
    desk.unsupported(&WindowRow {
        generation: 105,
        ..row(4)
    });
    desk.light(4, 1, false);
    assert_eq!(desk.asked(), [Message::Light(4, 1, false)]);
    // An earlier broker forwards the plain snapshot without the offer.
    desk.read(4);
    let [Message::Read(serial, 4, 0)] = desk.asked()[..] else {
        panic!("expected a read");
    };
    let bytes = offering(surface(4), 1).remove(0);
    let plain = Assembler::new(surface(4)).push(&bytes).unwrap().unwrap();
    desk.say(Message::ReadPart(serial, plain.parts().unwrap().remove(0)));
    assert_eq!(desk.told(), ["4 Ok((4, 2))"]);
    desk.unsupported(&row(4));
}
#[test]
fn a_partial_failed_or_mismatched_offer_does_not_enable_pointing() {
    let parts = offering(surface(4), 120);
    assert!(parts.len() > 2);
    for wrong in [
        Message::ReadFailed(1, ReadError::NotNow),
        Message::ReadPart(1, parts.last().unwrap().clone()),
        Message::ReadPart(1, offering(surface(9), 1).remove(0)),
    ] {
        let desk = Desk::default();
        desk.read(4);
        desk.run();
        desk.say(Message::ReadPart(1, parts[0].clone()));
        assert_eq!(
            desk.asked(),
            [Message::Read(1, 4, 0), Message::Read(1, 4, 1)]
        );
        desk.say(wrong);
        assert!(matches!(desk.told().as_slice(), [failure] if failure.starts_with("4 Err(")));
        // A complete answer arriving after failure is too late.
        desk.say(Message::ReadPart(1, offering(surface(4), 1).remove(0)));
        desk.unsupported(&row(4));
    }
}
#[test]
fn an_offer_does_not_follow_the_reader_to_another_desktop() {
    let desk = Desk::default();
    desk.support(4);
    desk.light(4, 1, false);
    desk.turn_on(SESSION + 1);
    assert_eq!(desk.asked(), []);
    desk.unsupported(&row(4));
    desk.support(4);
    desk.reader.turn(0, None);
    desk.unsupported(&row(4));
}
#[test]
fn another_desktop_cannot_finish_an_old_read() {
    let desk = Desk::default();
    let parts = offering(surface(4), 120);
    desk.read(4);
    assert_eq!(desk.asked(), [Message::Read(1, 4, 0)]);
    desk.reader.receive(Message::ReadPart(1, parts[0].clone()));
    desk.turn_on(SESSION + 1);
    assert_eq!(desk.asked(), []);
    assert_eq!(desk.told(), ["4 Err(NoAnswer)"]);
    for part in parts.into_iter().skip(1) {
        desk.say(Message::ReadPart(1, part));
    }
    desk.unsupported(&row(4));
}
#[test]
fn a_new_list_retires_offers_without_granting_new_ones() {
    let desk = Desk::default();
    for window in [4, 5, 6] {
        desk.support(window);
    }
    desk.reader.windows(|result| assert!(result.is_ok()));
    assert_eq!(desk.asked(), [Message::Windows(4)]);
    let replacement = WindowRow {
        generation: 200,
        ..row(4)
    };
    desk.say(Message::WindowRows(
        4,
        vec![replacement.clone(), row(5), row(7)],
    ));
    for missing in [row(4), replacement, row(6), row(7)] {
        desk.unsupported(&missing);
    }
    desk.light(5, 1, false);
    assert_eq!(desk.asked(), [Message::Light(5, 1, false)]);
}
#[test]
fn a_replacement_does_not_take_requests_for_the_previous_generation() {
    let desk = Desk::default();
    desk.support(4);
    let new = WindowRow {
        generation: 105,
        ..row(4)
    };
    desk.reader.read(&new, |result| assert!(result.is_ok()));
    desk.point(4, marks([1]));
    desk.light(4, 1, true);
    assert_eq!(desk.asked(), [Message::Read(2, 4, 0)]);
    let replacement = Surface {
        generation: 105,
        ..surface(4)
    };
    desk.say(Message::ReadPart(2, offering(replacement, 1).remove(0)));
    assert_eq!(desk.asked(), []);
    assert_eq!(desk.told(), ["point Err(NotDescribed)"]);
    desk.reader.light(&new, 2, false);
    desk.light(4, 1, true);
    assert_eq!(desk.asked(), [Message::Light(4, 2, false)]);
}
#[test]
fn a_temporary_read_failure_does_not_prevent_clearing_old_marks() {
    for why in [ReadError::NotNow, ReadError::Busy, ReadError::NoAnswer] {
        let desk = Desk::default();
        desk.support(4);
        desk.point(4, marks([2]));
        assert_eq!(desk.asked(), [Message::Point(2, 4, marks([2]))]);
        desk.say(Message::Pointed(2, vec![2]));
        assert_eq!(desk.told(), ["point Ok([2])"]);
        desk.read(4);
        desk.point(4, vec![]);
        assert_eq!(desk.asked(), [Message::Read(3, 4, 0)]);
        desk.say(Message::ReadFailed(3, why));
        assert_eq!(desk.asked(), [Message::Point(4, 4, vec![])]);
        desk.say(Message::Pointed(4, vec![]));
        assert_eq!(
            desk.told(),
            [format!("4 Err({why:?})"), "point Ok([])".into()]
        );
    }
}
#[test]
fn a_failed_layout_retires_the_offer_but_still_allows_a_clear() {
    let desk = Desk::default();
    desk.support(4);
    desk.point(4, marks([2]));
    assert_eq!(desk.asked(), [Message::Point(2, 4, marks([2]))]);
    desk.say(Message::Pointed(2, vec![2]));
    assert_eq!(desk.told(), ["point Ok([2])"]);
    desk.read(4);
    assert_eq!(desk.asked(), [Message::Read(3, 4, 0)]);
    desk.say(Message::ReadFailed(3, ReadError::NotDescribed));
    assert_eq!(desk.told(), ["4 Err(NotDescribed)"]);
    desk.unsupported(&row(4));
    desk.point(4, vec![]);
    let [Message::Point(serial, 4, ref clear)] = desk.asked()[..] else {
        panic!("a failed read must not strand the earlier marks")
    };
    assert!(clear.is_empty());
    desk.say(Message::Pointed(serial, vec![]));
    assert_eq!(desk.told(), ["point Ok([])"]);
}
#[test]
fn a_clear_survives_offer_eviction_or_an_incomplete_window_list() {
    for more_reads in [true, false] {
        let desk = Desk::default();
        desk.support(4);
        desk.point(4, marks([2]));
        assert_eq!(desk.asked(), [Message::Point(2, 4, marks([2]))]);
        desk.say(Message::Pointed(2, vec![2]));
        assert_eq!(desk.told(), ["point Ok([2])"]);
        if more_reads {
            for other in 10..18 {
                desk.support(other);
            }
        } else {
            desk.reader.windows(|result| assert!(result.is_ok()));
            assert_eq!(desk.asked(), [Message::Windows(3)]);
            desk.say(Message::WindowRows(3, (10..18).map(row).collect()));
        }
        desk.unsupported(&row(4));
        desk.point(4, vec![]);
        let [Message::Point(serial, 4, ref clear)] = desk.asked()[..] else {
            panic!("a clear was lost")
        };
        assert!(clear.is_empty());
        desk.say(Message::Pointed(serial, vec![]));
        assert_eq!(desk.told(), ["point Ok([])"]);
        desk.point(4, vec![]);
        assert_eq!(desk.asked(), []);
        assert_eq!(desk.told(), ["point Err(NotDescribed)"]);
    }
}
#[test]
fn a_clear_cannot_follow_a_replaced_or_reconnected_window() {
    for new_session in [true, false] {
        let desk = Desk::default();
        desk.support(4);
        desk.point(4, marks([2]));
        assert_eq!(desk.asked(), [Message::Point(2, 4, marks([2]))]);
        desk.say(Message::Pointed(2, vec![2]));
        assert_eq!(desk.told(), ["point Ok([2])"]);
        if new_session {
            desk.reader.turn(0, None);
        } else {
            desk.reader.windows(|result| assert!(result.is_ok()));
            assert_eq!(desk.asked(), [Message::Windows(3)]);
            desk.say(Message::WindowRows(
                3,
                vec![WindowRow {
                    generation: 200,
                    ..row(4)
                }],
            ));
        }
        desk.point(4, vec![]);
        assert_eq!(desk.asked(), []);
        assert_eq!(desk.told(), ["point Err(NotDescribed)"]);
    }
}
#[test]
fn the_reader_remembers_at_most_one_full_list_of_offers() {
    let desk = Desk::default();
    for window in 1..=9 {
        desk.support(window);
    }
    desk.unsupported(&row(1));
    desk.light(2, 2, false);
    desk.light(9, 3, true);
    assert_eq!(
        desk.asked(),
        [Message::Light(2, 2, false), Message::Light(9, 3, true)]
    );
}
#[test]
fn a_broker_without_pointing_gets_neither_message_and_can_still_read() {
    let desk = Desk::default();
    desk.read(4);
    assert_eq!(desk.asked(), [Message::Read(1, 4, 0)]);
    desk.say(Message::ReadPart(1, parts(surface(4), 7, 1).remove(0)));
    assert_eq!(desk.told(), ["4 Ok((4, 2))"]);
    desk.point(4, marks([1]));
    desk.light(4, 1, true);
    desk.point(4, vec![]);
    desk.windows("open");
    assert!(matches!(desk.asked().as_slice(), [Message::Windows(_)]));
    assert_eq!(
        desk.told(),
        ["point Err(NotDescribed)", "point Err(NotDescribed)"]
    );
    desk.end_first();
    assert_eq!(desk.told(), ["open Err(Gone)"]);
}
#[test]
fn marks_go_out_and_say_what_is_there() {
    let desk = Desk::default();
    desk.support(4);
    desk.point(4, marks([1, 2, 3]));
    assert_eq!(desk.asked(), [Message::Point(2, 4, marks([1, 2, 3]))]);
    assert!(desk.told().is_empty());
    desk.say(Message::Pointed(2, vec![1, 3]));
    assert_eq!(desk.told(), ["point Ok([1, 3])"]);
    desk.point(4, vec![]);
    assert_eq!(desk.asked(), [Message::Point(3, 4, vec![])]);
    desk.say(Message::Pointed(3, vec![]));
    desk.point(4, marks([1]));
    desk.run();
    desk.say(Message::ReadFailed(4, ReadError::Gone));
    assert_eq!(desk.told(), ["point Ok([])", "point Err(Gone)"]);
    assert_eq!(desk.asked(), [Message::Point(4, 4, marks([1]))]);
    desk.unsupported(&row(4));
}
#[test]
fn an_answer_with_other_numbers_is_refused() {
    let desk = Desk::default();
    desk.support(4);
    let part = parts(surface(4), 7, 1).remove(0);
    let bad = [
        Message::Pointed(2, vec![1, 4]),
        Message::Pointed(3, vec![1, 1]),
        Message::ReadPart(4, part),
    ];
    for answer in bad {
        desk.point(4, marks([1, 2, 3]));
        desk.run();
        desk.say(answer);
        assert_eq!(desk.told(), ["point Err(Bad)"]);
    }
    desk.asked();
    // Nor does such an answer end a look.
    desk.read(4);
    desk.run();
    desk.say(Message::Pointed(5, vec![1]));
    assert_eq!(desk.told(), ["4 Err(Bad)"]);
}
#[test]
fn marks_that_no_message_can_hold_are_not_sent() {
    let desk = Desk::default();
    let mut missing = marks([1]);
    missing[0].spot.node = 0;
    for wrong in [marks(1..=65), marks([1, 0]), missing] {
        desk.point(4, wrong);
        assert!(desk.told().is_empty());
        assert!(desk.asked().is_empty());
        assert_eq!(desk.told(), ["point Err(Bad)"]);
    }
    desk.point(0, marks([1]));
    desk.light(0, 1, true);
    assert!(desk.asked().is_empty());
    assert_eq!(desk.told(), ["point Err(Bad)"]);
    desk.reader.close();
    desk.point(4, marks(1..=65));
    desk.run();
    assert!(desk.told().is_empty());
}
#[test]
fn a_light_comes_after_its_marks_and_needs_no_answer() {
    let desk = Desk::default();
    desk.support(4);
    desk.support(9);
    desk.light(4, 2, false);
    assert_eq!(desk.asked(), [Message::Light(4, 2, false)]);
    assert_eq!(desk.reader.deadline(false), u64::MAX);
    desk.point(4, marks([1, 2]));
    // While these wait, the pointer goes over many. Only the last one counts, but a wish to scroll stays.
    desk.light(4, 1, false);
    desk.light(4, 2, true);
    for _ in 0..20 {
        desk.light(4, 1, false);
        desk.light(4, 0, false);
    }
    assert_eq!(desk.asked(), [Message::Point(4, 4, marks([1, 2]))]);
    desk.say(Message::Pointed(4, vec![1, 2]));
    assert_eq!(desk.told(), ["point Ok([1, 2])"]);
    assert_eq!(
        desk.asked(),
        [Message::Light(4, 2, true), Message::Light(4, 0, false)]
    );
    // One for another window is another one.
    desk.read(20);
    desk.run();
    desk.asked();
    desk.light(4, 1, false);
    desk.light(9, 0, false);
    desk.end_first();
    assert_eq!(
        desk.asked(),
        [Message::Light(4, 1, false), Message::Light(9, 0, false)]
    );
}
#[test]
fn clearing_a_highlight_cannot_cancel_a_click_behind_a_search() {
    let desk = Desk::default();
    desk.support(4);
    desk.find(9, question());
    desk.light(4, 2, true);
    desk.light(4, 0, true);
    assert_eq!(desk.asked(), [Message::Seek(2, 9, 0, question())]);
    desk.end_first();
    assert_eq!(
        desk.asked(),
        [Message::Light(4, 2, true), Message::Light(4, 0, false)]
    );
}
#[test]
fn a_click_waiting_behind_a_search_expires_even_if_the_search_can_still_answer() {
    for delay in [S - 1, S, S + 1] {
        let mut desk = Desk::default();
        desk.support(4);
        desk.find(9, question());
        desk.light(4, 2, true);
        desk.light(4, 0, false);
        assert_eq!(desk.asked(), [Message::Seek(2, 9, 0, question())]);
        desk.now += delay;
        desk.end_first();
        let mut expected = Vec::new();
        if delay < S {
            expected.push(Message::Light(4, 2, true));
        }
        expected.push(Message::Light(4, 0, false));
        assert_eq!(desk.asked(), expected, "delay {delay}");
        assert_eq!(desk.told(), ["find Err(Gone)"]);
    }
}
#[test]
fn a_light_that_cannot_go_out_is_forgotten() {
    let mut desk = Desk::default();
    desk.support(4);
    desk.full = true;
    desk.light(4, 2, false);
    desk.run();
    desk.full = false;
    assert!(desk.asked().is_empty());
    // Without a desktop too, and nobody is told.
    desk.light(4, 2, false);
    desk.reader.turn(0, None);
    assert_eq!(desk.reader.deadline(false), u64::MAX);
    desk.run();
    assert!(desk.asked().is_empty() && desk.told().is_empty());
    // It takes no place from what waits for an answer.
    desk.support(4);
    desk.support(9);
    desk.light(9, 1, true);
    for _ in 0..8 {
        desk.read(20)
    }
    desk.light(4, 2, true);
    assert_eq!(
        desk.asked(),
        [Message::Light(9, 1, true), Message::Read(7, 20, 0)]
    );
    assert!(desk.told().is_empty());
    for serial in 7..15 {
        desk.say(Message::ReadFailed(serial, ReadError::Gone))
    }
    assert_eq!(desk.asked().last(), Some(&Message::Light(4, 2, true)));
}
#[test]
fn the_last_light_counts_also_after_many() {
    let desk = Desk::default();
    for window in 4..=11 {
        desk.support(window);
    }
    desk.read(20);
    desk.run();
    desk.asked();
    for number in 1..=8 {
        desk.light(4, number, true)
    }
    desk.light(4, 9, true);
    desk.light(4, 0, false);
    // Of the other windows too, however many there are. The oldest of them all goes then.
    for window in 5..=11 {
        desk.light(window, 1, false)
    }
    desk.end_first();
    let mut last = vec![Message::Light(4, 0, false)];
    last.extend((5..=11).map(|window| Message::Light(window, 1, false)));
    assert_eq!(desk.asked(), last);
    // With fewer windows the wish to scroll stays, and only the last one.
    desk.read(20);
    desk.run();
    desk.asked();
    for number in 1..=9 {
        desk.light(4, number, true);
        desk.light(5, 1, false);
        desk.light(4, 0, false)
    }
    desk.end_first();
    assert_eq!(
        desk.asked(),
        [
            Message::Light(4, 9, true),
            Message::Light(5, 1, false),
            Message::Light(4, 0, false)
        ]
    );
    assert_eq!(desk.told(), ["20 Err(Gone)", "20 Err(Gone)"]);
}
