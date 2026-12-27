//! `appd` asks here as it will: a window is described, and then marks come for what is in it.
use super::{super::describing::Shown, *};
use crate::table::{Picked, RowData, Rows, Sort, Version};
use crate::*;
use std::cell::{Cell, RefCell};
use sumi_exchange::{
    semantics::{Node, Role, Snapshot, Spot, Surface, state},
    wire::ReadError,
};
use sumi_gfx::{Color, Format};

const SIZE: (u32, u32, u8) = (400, 260, 1);
const SHOWN: Shown = Shown {
    size: Some(SIZE),
    on_desk: true,
};
const CUSTOMER: u64 = 1;
const TOTAL: u64 = 2;
#[derive(Clone, PartialEq)]
struct Orders {
    version: Version,
    list: Vec<(u64, &'static str, &'static str)>,
}
impl Rows for Orders {
    fn len(&self) -> usize {
        self.list.len()
    }
    fn version(&self) -> Version {
        self.version
    }
    fn key(&self, at: usize) -> u64 {
        self.list[at].0
    }
    fn row(&self, at: usize) -> RowData {
        let (_, customer, total) = self.list[at];
        RowData::default()
            .cell(CUSTOMER, customer)
            .cell(TOTAL, total)
    }
}
/// A window with a table, a button, and a part that is private.
struct Shop {
    scene: Scene,
    orders: State<Rc<Orders>>,
    picked: State<Picked>,
    /// What the app was told.
    heard: Rc<RefCell<Vec<String>>>,
    built: Rc<Cell<usize>>,
}
impl Shop {
    fn new() -> Self {
        let names = [
            "Mori Paper",
            "North Paper",
            "Hana Binding",
            "Studio Ink",
            "Lantern Press",
            "Kawa Couriers",
            "West Print",
            "Ink & Co",
            "Heron Books",
        ];
        let totals = [
            "148.20", "84.70", "212.00", "36.30", "460.00", "24.50", "96.80", "188.00", "112.40",
        ];
        let list = (1..).zip(names).zip(totals);
        let orders = State::new(Rc::new(Orders {
            version: Version::new(),
            list: list
                .map(|((key, name), total)| (key, name, total))
                .collect(),
        }));
        let (picked, by) = (State::new(Picked::default()), State::new(None));
        let heard: Rc<RefCell<Vec<String>>> = Rc::default();
        let built = Rc::new(Cell::new(0));
        let (all, log, count) = (orders.clone(), heard.clone(), built.clone());
        let chosen = picked.clone();
        let mut scene = Scene::new(move |_| {
            count.set(count.get() + 1);
            let says = |what: &'static str| {
                let log = log.clone();
                move || log.borrow_mut().push(what.into())
            };
            let (pay, open, sort, focus) = (says("pay"), says("open"), says("sort"), says("focus"));
            let columns = vec![
                TableColumn {
                    sorts: true,
                    ..TableColumn::new(CUSTOMER, "Customer")
                },
                TableColumn::new(TOTAL, "Total"),
            ];
            let table = Table::new(columns, all.get(), chosen.binding())
                .label("Orders")
                .sorted(by.binding())
                .on_sort(move |_: Sort| sort())
                .on_open(move |_| open())
                .on_unasked_focus(move |_| focus())
                .grow(1);
            let secret = Column::new((Button::new("Private", says("private")),)).private();
            Column::new((
                table,
                Row::new((Button::new("Mark as paid", pay), Text::new("9 orders"))),
                secret,
            ))
        });
        scene.update(SIZE.0, SIZE.1, SIZE.2).unwrap();
        Self {
            scene,
            orders,
            picked,
            heard,
            built,
        }
    }
    fn target(&mut self) -> Target<'_> {
        Target::new(&mut self.scene, 1, (104, 4), SHOWN)
    }
    fn read(&mut self) -> Snapshot {
        let surface = Surface {
            session: 1,
            generation: 104,
            window: 4,
        };
        self.scene.describe(surface).unwrap()
    }
    fn point(&mut self, marks: &[Mark]) -> Message {
        point(7, 4, marks, [self.target()], false)
    }
    /// Whether the loop makes a picture now.
    fn due(&mut self) -> bool {
        self.scene.update(SIZE.0, SIZE.1, SIZE.2).unwrap()
    }
    fn picture(&mut self) -> Vec<u32> {
        self.due();
        let mut px = vec![0; (SIZE.0 * SIZE.1) as usize];
        let wide = SIZE.0 as usize;
        let mut c = Canvas::new(&mut px, SIZE.0, SIZE.1, wide, 1, Format::Opaque).unwrap();
        self.scene.paint(&mut c, true).unwrap();
        px
    }
    fn red(&mut self) -> usize {
        let seal = Color::rgb(self.scene.env.theme.seal).premultiplied();
        let px = self.picture();
        px.iter()
            .filter(|px| **px & 0xffffff == seal & 0xffffff)
            .count()
    }
}
fn called<'a>(s: &'a Snapshot, label: &str) -> &'a Node {
    s.nodes.iter().find(|n| n.label == label).unwrap()
}
fn table(s: &Snapshot) -> u64 {
    s.nodes.iter().find(|n| n.role == Role::Table).unwrap().id
}
fn mark(number: u16, node: u64, key: Option<u64>) -> Mark {
    Mark {
        number,
        spot: Spot { node, key },
    }
}

#[test]
fn a_mark_comes_into_a_picture_of_an_idle_window() {
    let mut shop = Shop::new();
    let told = shop.read();
    shop.picture();
    assert!(!shop.due());
    let marks = [
        mark(1, table(&told), Some(2)),
        mark(2, called(&told, "Mark as paid").id, None),
    ];
    assert_eq!(shop.point(&marks), Message::Pointed(7, vec![1, 2]));
    assert!(shop.due());
    let red = shop.red();
    assert!(red > 0 && !shop.due());
    // It stays when the app makes its window anew.
    let mut orders = shop.orders.get();
    Rc::make_mut(&mut orders).list.swap(0, 1);
    shop.orders.set(orders);
    assert!(shop.due());
    assert_eq!(shop.red(), red);
    // Standing out is a picture too, and so is that all are gone.
    light(4, 2, false, [shop.target()], false);
    assert!(shop.due());
    assert!(shop.red() > red);
    assert_eq!(shop.point(&[]), Message::Pointed(7, vec![]));
    assert!(shop.due());
    assert_eq!(shop.red(), 0);
}
#[test]
fn a_light_has_the_same_receipt_even_if_nothing_was_drawn() {
    let mut shop = Shop::new();
    let told = shop.read();
    shop.point(&[mark(1, table(&told), Some(2))]);
    for (window, number, bring, ending) in [
        (4, 1, true, false),
        (4, 0, false, false),
        (4, 5, true, false),
        (5, 1, false, false),
        (4, 1, true, true),
    ] {
        assert_eq!(
            light(window, number, bring, [shop.target()], ending),
            Message::Light(window, number, bring)
        );
    }
    assert!(shop.heard.borrow().is_empty());
}
#[test]
fn pointing_changes_neither_data_nor_revision() {
    let mut shop = Shop::new();
    let told = shop.read();
    let marks = [
        mark(1, table(&told), Some(2)),
        mark(2, called(&told, "Mark as paid").id, None),
    ];
    assert_eq!(shop.point(&marks), Message::Pointed(7, vec![1, 2]));
    shop.picture();
    // Nobody who reads the window is told of them.
    assert_eq!(shop.read(), told);
    light(4, 1, false, [shop.target()], false);
    shop.picture();
    assert_eq!(shop.read(), told);
    // With the last row in view the places are other ones, and the content is the same.
    shop.point(&[mark(1, table(&told), Some(9))]);
    light(4, 1, true, [shop.target()], false);
    shop.picture();
    let after = shop.read();
    assert_eq!(after.revision, told.revision);
    assert_ne!(after.nodes, told.nodes);
}
#[test]
fn no_handler_of_the_app_runs() {
    let mut shop = Shop::new();
    let told = shop.read();
    shop.picture();
    let (built, focus) = (shop.built.get(), shop.scene.focused());
    for (key, bring) in [(2, false), (9, true), (1, true)] {
        let marks = [
            mark(1, table(&told), Some(key)),
            mark(2, called(&told, "Mark as paid").id, None),
        ];
        assert_eq!(shop.point(&marks), Message::Pointed(7, vec![1, 2]));
        for number in [1, 2, 0] {
            light(4, number, bring, [shop.target()], false);
            shop.picture();
        }
    }
    shop.point(&[]);
    shop.picture();
    assert_eq!(*shop.heard.borrow(), Vec::<String>::new());
    assert_eq!(shop.picked.get(), Picked::default());
    assert_eq!((shop.built.get(), shop.scene.focused()), (built, focus));
}
#[test]
fn a_mark_on_a_private_part_is_refused() {
    let mut shop = Shop::new();
    let told = shop.read();
    assert!(told.nodes.iter().all(|n| n.label != "Private"));
    let private = told.nodes.iter().find(|n| n.states & state::PRIVATE != 0);
    let private = private.unwrap().id;
    // The answer is the same as for something that is not there.
    for node in [private, private + 1, 9_999] {
        let marks = [mark(1, node, None), mark(2, table(&told), Some(3))];
        assert_eq!(shop.point(&marks), Message::Pointed(7, vec![2]));
    }
}
#[test]
fn a_window_without_a_description_has_no_marks() {
    // It has given no numbers.
    let mut shop = Shop::new();
    assert_eq!(
        shop.point(&[mark(1, 2, None), mark(2, 3, Some(1))]),
        Message::Pointed(7, vec![])
    );
    let mut new = Scene::new(|_| Text::new("Orders"));
    let hidden = Shown::default();
    let target = Target::new(&mut new, 1, (104, 4), hidden);
    let marks = [mark(1, 2, None)];
    assert_eq!(
        point(7, 4, &marks, [target], false),
        Message::Pointed(7, vec![])
    );
}
#[test]
fn a_window_that_is_gone_says_so() {
    let mut shop = Shop::new();
    let told = shop.read();
    let marks = [mark(1, table(&told), Some(2))];
    let gone = Message::ReadFailed(7, ReadError::Gone);
    assert_eq!(point(7, 5, &marks, [shop.target()], false), gone);
    assert_eq!(point(7, 4, &marks, [shop.target()], true), gone);
    assert_eq!(shop.red(), 0);
    // One that is hidden for now has them when it comes back.
    let mut target = shop.target();
    target.shown.on_desk = false;
    assert_eq!(
        point(7, 4, &marks, [target], false),
        Message::Pointed(7, vec![1])
    );
    assert!(shop.red() > 0);
    shop.scene.close();
    assert_eq!(shop.point(&marks), gone);
}
/// The marks are for what is in the window now, also if no picture had it yet.
#[test]
fn rows_that_changed_just_before_count() {
    let mut shop = Shop::new();
    let told = shop.read();
    shop.picture();
    let mut orders = shop.orders.get();
    let changed = Rc::make_mut(&mut orders);
    changed.version = Version::new();
    changed.list.remove(1);
    changed.list.push((77, "New Paper", "12.00"));
    shop.orders.set(orders);
    let marks = [
        mark(1, table(&told), Some(2)),
        mark(2, table(&told), Some(77)),
    ];
    assert_eq!(shop.point(&marks), Message::Pointed(7, vec![2]));
}
#[test]
fn a_window_that_cannot_be_laid_out_is_not_described() {
    let mut shop = Shop::new();
    let told = shop.read();
    let marks = [mark(1, table(&told), Some(2))];
    shop.point(&marks);
    assert!(shop.red() > 0);
    let mut target = shop.target();
    target.shown.size = Some((400, 260, 9));
    assert_eq!(
        point(7, 4, &marks, [target], false),
        Message::ReadFailed(7, ReadError::NotDescribed)
    );
    assert_eq!(shop.red(), 0);
}
#[test]
fn clearing_marks_does_not_require_a_layout() {
    let mut shop = Shop::new();
    let told = shop.read();
    let marks = [mark(1, table(&told), Some(2))];
    for size in [Some((400, 260, 9)), None, Some(SIZE)] {
        assert_eq!(shop.point(&marks), Message::Pointed(7, vec![1]));
        assert!(shop.red() > 0);
        let built = shop.built.get();
        shop.scene.dirty.set(true);
        let mut target = shop.target();
        target.shown.size = size;
        assert_eq!(
            point(7, 4, &[], [target], false),
            Message::Pointed(7, vec![])
        );
        assert_eq!(shop.built.get(), built);
        assert_eq!(shop.red(), 0);
    }
}
#[test]
fn a_cancelled_shutdown_does_not_restore_cleared_marks() {
    let mut shop = Shop::new();
    let told = shop.read();
    let marks = [mark(1, table(&told), Some(2))];
    shop.point(&marks);
    assert!(shop.red() > 0);
    assert_eq!(
        point(7, 4, &[], [shop.target()], true),
        Message::ReadFailed(7, ReadError::Gone)
    );
    assert_eq!(shop.red(), 0);
}
#[test]
fn a_window_waiting_for_its_document_does_not_reuse_the_old_layout() {
    let mut shop = Shop::new();
    let told = shop.read();
    let marks = [mark(1, table(&told), Some(2))];
    shop.point(&marks);
    assert!(shop.red() > 0);
    let mut target = shop.target();
    target.shown = Shown::default();
    assert_eq!(
        point(7, 4, &marks, [target], false),
        Message::Pointed(7, vec![])
    );
    assert_eq!(shop.red(), 0);
}
/// A row of the next document can have the key of one in this.
#[test]
fn another_document_has_no_marks() {
    let mut shop = Shop::new();
    let told = shop.read();
    let old = mark(1, table(&told), Some(2));
    shop.point(&[old]);
    assert!(shop.red() > 0);
    shop.scene.change_document();
    assert_eq!(shop.red(), 0);
    // Even a delayed request must not match the same row key in this document.
    assert_eq!(shop.point(&[old]), Message::Pointed(7, vec![]));
    let new = shop.read();
    assert_ne!(table(&told), table(&new));
    let fresh = mark(2, table(&new), Some(2));
    assert_eq!(shop.point(&[old, fresh]), Message::Pointed(7, vec![2]));
    assert!(shop.red() > 0);
}
#[test]
fn a_busy_channel_only_retries_the_receipt_and_never_replays_a_scroll() {
    let mut receipts = Receipts::default();
    let click = Message::Light(4, 9, true);
    receipts.queue(click.clone());
    receipts.queue(Message::Light(5, 1, false));
    receipts.queue(Message::Light(6, 2, false));
    assert_eq!(receipts.deadline(), 0);
    let mut sent = Vec::new();
    receipts.retry(20, |m| {
        sent.push(m.clone());
        matches!(m, Message::Light(5, ..))
    });
    assert_eq!(sent.len(), 3);
    let due = receipts.deadline();
    assert!(due > 20 && due < u64::MAX);
    receipts.retry(due - 1, |_| panic!("busy loop"));
    receipts.forget(6);
    receipts.retry(due, |m| {
        sent.push(m.clone());
        false
    });
    assert_eq!(&sent[3..], std::slice::from_ref(&click));
    let next = receipts.deadline();
    assert!(next > due && next < u64::MAX);
    receipts.retry(next, |m| {
        sent.push(m.clone());
        true
    });
    assert_eq!(sent[4..], [click]);
    assert_eq!(receipts.deadline(), u64::MAX);
    receipts.queue(Message::Light(5, 2, false));
    receipts.forget(5);
    receipts.retry(next, |_| panic!("a new list replaced that mark"));
}

/// No test on the host runs the loop, so this reads it.
#[test]
fn the_loop_draws_marks_and_forgets_them_with_the_desktop() {
    let text = include_str!("../../runtime.rs");
    let main = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let wait = main.split("pub(super) fn wait(").nth(1).unwrap();
    // The windows beside the main one have marks too.
    let one_line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let all = "main.point(&[]); for root in self.roots.values_mut() { root.surface.unmark() }";
    assert_eq!(main.matches(all).count(), 1);
    let other = one_line(include_str!("../auxiliary.rs"));
    let one = "fn unmark(&mut self) { self.scene.point(&[]); }";
    assert_eq!(other.matches(one).count(), 1);
    let place = |line: &str| {
        assert_eq!(main.matches(line).count(), 1, "{line}");
        wait.find(line).unwrap()
    };
    let steps = [
        "Some(Message::Point(serial, window, marks)) => {",
        "Some(Message::Light(window, number, bring)) => {",
        "let receipt = pointing::light(window, number, bring, windows, ending);",
        "self.receipts.queue(receipt);",
        "Some(message) => self.reader.receive(message),",
        "if !self.arm_clipboard() {",
        "if self.clipboard.desktop.is_none() { self.unmark(scene) }",
    ];
    assert!(steps.map(place).is_sorted());
    let main = main.replace(" .", ".");
    for line in [
        "self.receipts.deadline(),",
        "self.receipts.retry(clock_get(), |m| desktop.send_reading(m).is_ok());",
        "Some(Message::Point(serial, window, marks)) => { self.receipts.forget(window);",
        "let window = r.surface.target(self.session).surface.window; \
         self.receipts.forget(window); self.describing.hidden(window); self.finding.hidden(window); \
         r.surface.destroy(self.session_ending);",
        "self.receipts = pointing::Receipts::default();",
    ] {
        assert!(main.contains(line), "missing {line}");
    }
}
