//! `appd` asks here as it will: part 0, then the others one after the other. Between them `Shop` does what the
//! run loop does: it sends what there is to say, and gives a turn when nothing else is to be done.
use super::{super::describing::Shown, super::*, *};
use crate::table::{Amount, Picked, RowData, Sort, Version};
use std::cell::Cell;
use sumi_exchange::{
    find::{Assembler, By, Filter, Found, KeyedAssembler, Test, Value},
    semantics::{Role, Snapshot, Spot, Worth},
    wire::Mark,
};

const MS: u64 = 1_000_000;
const NUMBER: u64 = 1;
const TOTAL: u64 = 2;
const COST: u64 = 3;
const SURFACE: Surface = Surface {
    session: 1,
    generation: 104,
    window: 4,
};
const SHOWN: Shown = Shown {
    size: Some((400, 300, 1)),
    on_desk: true,
};
/// Each row that is read takes so long.
#[derive(Clone)]
struct Orders {
    version: Version,
    keys: Vec<u64>,
    key_reads: Cell<usize>,
    totals: Vec<i64>,
    clock: Rc<Cell<u64>>,
    row: u64,
    /// From this place on it is 10 milliseconds.
    slow: usize,
    first: String,
}
impl crate::table::Rows for Orders {
    fn len(&self) -> usize {
        self.totals.len()
    }
    fn version(&self) -> Version {
        self.version
    }
    fn key(&self, at: usize) -> u64 {
        self.key_reads.set(self.key_reads.get() + 1);
        self.keys[at]
    }
    fn row(&self, at: usize) -> RowData {
        let took = if at < self.slow { self.row } else { 10 * MS };
        self.clock.set(self.clock.get() + took);
        RowData::default()
            .cell(NUMBER, format!("{}{}", self.first, self.totals[at]))
            .cell(TOTAL, format!("€ {}", self.totals[at]))
            .cell(COST, "secret")
    }
    fn amount(&self, at: usize, column: u64) -> Option<i64> {
        (column == TOTAL).then(|| self.totals[at])
    }
}
struct Shop {
    finding: Finding,
    clock: Rc<Cell<u64>>,
    orders: State<Rc<Orders>>,
    picked: State<Picked>,
    by: State<Option<Sort>>,
    /// Whether the table is there, and whether it is in a private part.
    place: State<(bool, bool)>,
    note: State<String>,
    /// No column is told.
    none: State<bool>,
    scene: Scene,
    surface: Surface,
    shown: Shown,
}
impl Shop {
    /// The totals go up from 1, and `row` nanoseconds pass for each row that is read.
    fn new(rows: i64, row: u64) -> Self {
        let clock = Rc::new(Cell::new(1_000 * MS));
        let orders = State::new(Rc::new(Orders {
            version: Version::new(),
            keys: (1..=rows as u64).collect(),
            key_reads: Cell::new(0),
            totals: (1..=rows).collect(),
            clock: clock.clone(),
            row,
            slow: usize::MAX,
            first: String::new(),
        }));
        let (picked, by) = (State::new(Picked::default()), State::new(None));
        let place = State::new((true, false));
        let (all, chosen, sort, at) = (orders.clone(), picked.clone(), by.clone(), place.clone());
        let note = State::new(String::new());
        let none = State::new(false);
        let (text, secret) = (note.clone(), none.clone());
        let mut scene = Scene::new(move |_| {
            let number = TableColumn {
                sorts: true,
                ..TableColumn::new(NUMBER, "Order")
            };
            let total = TableColumn {
                amount: Some(Amount::Number {
                    digits: 0,
                    unit: "EUR".into(),
                }),
                ..TableColumn::new(TOTAL, "Total")
            };
            let cost = TableColumn {
                private: true,
                ..TableColumn::new(COST, "Our cost")
            };
            let mut columns = vec![number, total, cost];
            if secret.get() {
                columns.iter_mut().for_each(|c| c.private = true)
            }
            let table = Table::new(columns, all.get(), chosen.binding())
                .label("Orders")
                .sorted(sort.binding())
                .key(5);
            let (there, private) = at.get();
            let table = if there { table } else { Text::new("None") };
            let around = Column::new((table,)).grow(1);
            Column::new((
                if private { around.private() } else { around },
                TextEditor::new(text.binding()).label("Note").key(6),
            ))
        });
        scene.update(400, 300, 1).unwrap();
        Self {
            finding: Finding::default(),
            clock,
            orders,
            picked,
            by,
            place,
            note,
            none,
            scene,
            surface: SURFACE,
            shown: SHOWN,
        }
    }
    fn described(&mut self) -> Snapshot {
        self.scene.describe(self.surface).unwrap()
    }
    /// The number of a node with this name.
    fn number(&mut self, role: Role, label: &str) -> u64 {
        let nodes = self.described().nodes;
        let mut its = nodes.iter().filter(|n| n.role == role);
        its.find(|n| n.label == label).unwrap().id
    }
    /// The largest total.
    fn largest(&mut self) -> Query {
        Query {
            table: self.number(Role::Table, "Orders"),
            sort: Some((By::Column(self.number(Role::Header, "Total")), true)),
            first: 2,
            ..Query::default()
        }
    }
    fn ask(&mut self, serial: u64, part: u16, q: &Query) {
        self.request(serial, part, q, None)
    }
    fn request(&mut self, serial: u64, part: u16, q: &Query, keyed: Option<Surface>) {
        let asked = Asked {
            serial,
            window: keyed.unwrap_or(SURFACE).window,
            part,
        };
        let windows = [Target {
            scene: &mut self.scene,
            surface: self.surface,
            shown: self.shown,
        }];
        let now = self.clock.get();
        self.finding
            .ask(asked, q.clone(), keyed, windows, false, now)
    }
    fn turn(&mut self) {
        let clock = self.clock.clone();
        let windows = [Target {
            scene: &mut self.scene,
            surface: self.surface,
            shown: self.shown,
        }];
        self.finding.turn(windows, false, || clock.get())
    }
    /// What it says now, as it goes over the channel.
    fn says(&mut self) -> Option<Message> {
        let m = self.finding.say()?;
        Some(Message::decode(&m.encode().unwrap()).unwrap())
    }
    /// The answer, and after how many turns it came.
    fn answer(&mut self, serial: u64, q: &Query) -> (sumi_exchange::find::Answer, usize) {
        let (mut set, mut turns) = (Assembler::new(), 0);
        for n in 0.. {
            if n > 0 {
                self.ask(serial, n, q)
            }
            let m = loop {
                if let Some(m) = self.says() {
                    break m;
                }
                assert_eq!(self.finding.deadline(), 0);
                self.turn();
                turns += 1
            };
            let Message::Found(its, part) = m else {
                panic!("{m:?}")
            };
            assert_eq!(its, serial);
            if let Some(answer) = set.push(&part).unwrap() {
                // Nothing is left, and nothing more is said.
                assert_eq!((self.says(), self.finding.deadline()), (None, u64::MAX));
                return (answer, turns);
            }
        }
        unreachable!()
    }
    fn find(&mut self, q: &Query) -> Found {
        self.ask(7, 0, q);
        let found = self.answer(7, q).0.unwrap();
        found.answers(q).unwrap();
        found
    }
    /// Finish an opt-in search, checking both the wire format and the original question.
    fn keyed_answer(
        &mut self,
        q: &Query,
        format: &[u8; 4],
    ) -> (sumi_exchange::find::Answer, PageKeys) {
        while self.finding.walk.is_some() {
            self.turn()
        }
        let mut set = KeyedAssembler::new(q).unwrap();
        for n in 0.. {
            if n > 0 {
                self.request(7, n, q, Some(SURFACE))
            }
            let Some(Message::Found(7, part)) = self.says() else {
                panic!("no answer")
            };
            assert!(part.starts_with(format));
            if let Some(reply) = set.push(&part).unwrap() {
                assert_eq!((self.says(), self.finding.deadline()), (None, u64::MAX));
                return reply;
            }
        }
        unreachable!()
    }
    fn refused(&mut self, q: &Query) -> Refused {
        self.ask(7, 0, q);
        self.answer(7, q).0.err().unwrap()
    }
    /// The app has other rows from now on.
    fn change(&mut self, change: impl FnOnce(&mut Orders)) {
        let mut new = (*self.orders.get()).clone();
        change(&mut new);
        self.orders.update(|orders| *orders = Rc::new(new))
    }
}
fn failed(serial: u64, why: ReadError) -> Option<Message> {
    Some(Message::ReadFailed(serial, why))
}

#[test]
fn only_the_page_gets_keys_from_the_rows_before_the_sort() {
    let mut shop = Shop::new(5_000, MS / 50);
    // Two offscreen orders with identical public cells.
    shop.change(|o| {
        o.totals[4898] = 4900;
        o.keys[4898] = 90_001;
        o.keys[4899] = 90_002;
    });
    shop.scene.update(400, 300, 1).unwrap();
    let q = Query {
        skip: 100,
        keep: true,
        ..shop.largest()
    };
    let original = shop.orders.get();
    shop.request(7, 0, &q, Some(SURFACE));
    shop.turn();
    assert!(shop.finding.walk.is_some());
    original.key_reads.set(0);
    shop.change(|o| {
        o.keys.reverse();
        o.totals.reverse();
    });
    let (answer, keys) = shop.keyed_answer(&q, b"SFA2");
    let found = answer.unwrap();
    assert!(found.kept && found.rows.len() == 5_000);
    let page = found.page(&q);
    assert_eq!(page[0], page[1]);
    assert_eq!(page[0][1].text, "€ 4900");
    assert!(found.rows.iter().all(|row| row.len() == 2));
    assert_eq!(keys.as_slice(), [Some(90_001), Some(90_002)]);
    assert_eq!(original.key_reads.get(), 2);

    // A real mark can bring the first order into view after the sort.
    let marks = [Mark {
        number: 1,
        spot: Spot {
            node: q.table,
            key: keys.as_slice()[0],
        },
    }];
    let in_view = |s: Snapshot| {
        s.nodes
            .iter()
            .any(|n| n.key == Some(90_001) && n.bounds.is_some())
    };
    assert!(!in_view(shop.described()));
    assert_eq!(shop.scene.point(&marks), [1]);
    shop.scene.light(1, true);
    assert!(in_view(shop.described()));
    assert!(shop.picked.get().keys.is_empty());
    shop.change(|o| {
        let at = o.keys.iter().position(|&k| k == 90_001).unwrap();
        o.totals.remove(at);
        o.keys.remove(at);
        o.version = Version::new();
    });
    shop.scene.update(400, 300, 1).unwrap();
    assert!(shop.scene.point(&marks).is_empty());
}

#[test]
fn groups_refusals_and_partial_answers_stay_plain() {
    let mut shop = Shop::new(100, 0);
    let q = shop.largest();
    let grouped = Query {
        group: Some((shop.number(Role::Header, "Order"), None)),
        sort: None,
        ..q.clone()
    };
    shop.request(7, 0, &grouped, Some(SURFACE));
    let (answer, keys) = shop.keyed_answer(&grouped, b"SFA1");
    assert!(answer.unwrap().complete && keys.as_slice().is_empty());
    let absent = Query {
        table: 9999,
        ..q.clone()
    };
    shop.request(7, 0, &absent, Some(SURFACE));
    let (answer, keys) = shop.keyed_answer(&absent, b"SFA1");
    assert_eq!(answer.err(), Some(Refused::NoTable));
    assert!(keys.as_slice().is_empty());

    let mut shop = Shop::new(5_000, 2 * MS);
    let q = shop.largest();
    shop.request(7, 0, &q, Some(SURFACE));
    let (answer, keys) = shop.keyed_answer(&q, b"SFA1");
    assert!(!answer.unwrap().complete && keys.as_slice().is_empty());
    shop.request(7, 0, &q, Some(SURFACE));
    shop.turn();
    shop.place.set((true, true));
    let (answer, keys) = shop.keyed_answer(&q, b"SFA1");
    assert_eq!(answer.err(), Some(Refused::Private));
    assert!(keys.as_slice().is_empty());
}

#[test]
fn a_replacement_cannot_begin_continue_or_collect_a_keyed_search() {
    let mut shop = Shop::new(5_000, MS / 50);
    let q = Query {
        keep: true,
        ..shop.largest()
    };
    for replacement in [
        Surface {
            generation: 105,
            ..SURFACE
        },
        Surface {
            session: 2,
            ..SURFACE
        },
        Surface {
            window: 5,
            ..SURFACE
        },
    ] {
        shop.surface = replacement;
        shop.request(7, 0, &q, Some(SURFACE));
        assert_eq!(shop.says(), failed(7, ReadError::Gone));
        shop.surface = SURFACE;
        shop.request(8, 0, &q, Some(SURFACE));
        shop.turn();
        assert!(shop.finding.walk.is_some());
        shop.surface = replacement;
        shop.turn();
        assert_eq!(shop.says(), failed(8, ReadError::Gone));

        shop.surface = SURFACE;
        shop.request(9, 0, &q, Some(SURFACE));
        while shop.finding.walk.is_some() {
            shop.turn()
        }
        assert!(matches!(shop.says(), Some(Message::Found(9, _))));
        assert!(shop.finding.kept.is_some());
        shop.surface = replacement;
        // Even a follow-up that names the new generation cannot collect the old parts.
        let next = if replacement.window == SURFACE.window {
            replacement
        } else {
            SURFACE
        };
        shop.request(9, 1, &q, Some(next));
        assert_eq!(shop.says(), failed(9, ReadError::Gone));
        assert_eq!(shop.finding.deadline(), u64::MAX);
    }
}

#[test]
fn cached_parts_match_the_question_kind_serial_and_next_part() {
    let mut shop = Shop::new(5_000, 0);
    let q = Query {
        keep: true,
        ..shop.largest()
    };
    let other = Query {
        skip: 1,
        ..q.clone()
    };
    let keyed = Some(SURFACE);
    for (first, next, serial, n, query) in [
        (keyed, None, 7, 1, &q),
        (None, keyed, 7, 1, &q),
        (keyed, keyed, 7, 1, &other),
        (keyed, keyed, 8, 1, &q),
        (keyed, keyed, 7, 2, &q),
    ] {
        shop.request(7, 0, &q, first);
        shop.turn();
        let Some(Message::Found(7, part)) = shop.says() else {
            panic!("no first part")
        };
        assert!(part.starts_with(if first.is_some() { b"SFA2" } else { b"SFA1" }));
        assert!(shop.finding.kept.is_some());
        shop.request(serial, n, query, next);
        assert_eq!(shop.says(), failed(serial, ReadError::NoAnswer));
        assert_eq!(shop.finding.deadline(), u64::MAX);
    }
    // On the old Find wire only the query of part zero counts.
    shop.ask(7, 0, &q);
    shop.turn();
    assert!(matches!(shop.says(), Some(Message::Found(7, _))));
    shop.ask(7, 1, &other);
    assert!(matches!(shop.says(), Some(Message::Found(7, part)) if part.starts_with(b"SFA1")));
}

#[test]
fn a_keyed_search_can_be_cancelled_hidden_or_expire() {
    let mut shop = Shop::new(5_000, MS / 50);
    let q = Query {
        keep: true,
        ..shop.largest()
    };
    shop.request(7, 0, &q, Some(SURFACE));
    shop.turn();
    shop.ask(8, 0, &q);
    assert_eq!(shop.says(), failed(7, ReadError::NoAnswer));
    shop.request(9, 0, &q, Some(SURFACE));
    assert_eq!(shop.says(), failed(8, ReadError::NoAnswer));
    // Closing an auxiliary window discards even a part already queued to send.
    for part in [0, 1] {
        if part == 1 {
            shop.request(9, 0, &q, Some(SURFACE));
        }
        while shop.finding.walk.is_some() {
            shop.turn()
        }
        if part == 1 {
            assert!(matches!(shop.says(), Some(Message::Found(9, _))));
            shop.request(9, 1, &q, Some(SURFACE));
        }
        assert!(matches!(
            shop.finding.say.front(),
            Some((4, Message::Found(9, _)))
        ));
        shop.finding.hidden(4);
        assert_eq!(shop.says(), failed(9, ReadError::NotNow));
        assert_eq!(shop.finding.deadline(), u64::MAX);
    }
    shop.request(10, 0, &q, Some(SURFACE));
    while shop.finding.walk.is_some() {
        shop.turn()
    }
    assert!(matches!(shop.says(), Some(Message::Found(10, _))));
    shop.clock.set(shop.clock.get() + 2_000 * MS);
    shop.request(10, 1, &q, Some(SURFACE));
    assert_eq!(shop.says(), failed(10, ReadError::NoAnswer));
}

#[test]
fn find_moves_nothing_on_the_screen() {
    let mut shop = Shop::new(5_000, 0);
    let paint = |scene: &mut Scene| {
        let mut px = vec![0; 400 * 300];
        let mut canvas = Canvas::new(&mut px, 400, 300, 400, 1, Format::Opaque).unwrap();
        scene.paint(&mut canvas, true).unwrap();
        px
    };
    shop.picked.set(Picked {
        keys: [2_500, 7].into(),
        lead: Some(2_500),
        anchor: None,
    });
    shop.by.set(Some(Sort {
        column: NUMBER,
        down: false,
    }));
    shop.scene.update(400, 300, 1).unwrap();
    let q = shop.largest();
    // The first picture with a selected row can change what is selected in the window.
    let picture = paint(&mut shop.scene);
    let before = shop.described();
    let focus = shop.scene.focused();
    let found = shop.find(&q);
    let rows: Vec<_> = found.page(&q).iter().map(|row| &*row[1].text).collect();
    assert_eq!(rows, ["€ 5000", "€ 4999"]);
    assert_eq!(
        (found.all, found.shares_first, found.complete),
        (5_000, 1, true)
    );
    // The places of what is on the screen, so also how far it is scrolled, and the revision.
    assert!(shop.described() == before);
    assert!(paint(&mut shop.scene) == picture);
    assert!(!shop.scene.redraw);
    assert_eq!(shop.picked.get().keys, [7, 2_500].into());
    assert_eq!(shop.by.get().unwrap().column, NUMBER);
    assert_eq!(shop.scene.focused(), focus);
}
/// The loop gives a turn only if nothing else waits, so each has to be short.
#[test]
fn input_goes_first_in_a_long_search() {
    // A second for all rows.
    let mut shop = Shop::new(5_000, MS / 5);
    let q = shop.largest();
    let start = shop.clock.get();
    shop.ask(7, 0, &q);
    assert_eq!(shop.clock.get(), start);
    let mut turns = 0;
    let part = loop {
        if let Some(part) = shop.says() {
            break part;
        }
        // A key comes in between, and is in the window at once.
        if turns == 20 {
            let note = shop.scene.id(6).unwrap();
            shop.scene.focus(note).unwrap();
            shop.scene.edit(Edit::Insert("x")).unwrap();
            shop.scene.update(400, 300, 1).unwrap();
            assert_eq!(shop.note.get(), "x");
        }
        let before = shop.clock.get();
        shop.turn();
        let took = shop.clock.get() - before;
        // With the row that goes over it, and those that are drawn after the key.
        let drawn = if turns == 20 { 20 } else { 0 };
        assert!(took <= SLICE_NS + (1 + drawn) * MS / 5, "{took}");
        turns += 1
    };
    assert!(turns > 100, "{turns}");
    assert!(matches!(part, Message::Found(7, _)));
}
/// Also if only some rows are slow, and nobody could know it before.
#[test]
fn a_slice_is_over_after_the_row_that_took_too_long() {
    let mut shop = Shop::new(1_100, MS / 100);
    shop.change(|orders| orders.slow = 1_000);
    shop.scene.update(400, 300, 1).unwrap();
    let q = shop.largest();
    shop.ask(7, 0, &q);
    let mut longest = 0;
    while shop.finding.walk.is_some() {
        let before = shop.clock.get();
        shop.turn();
        longest = longest.max(shop.clock.get() - before)
    }
    assert!(
        (10 * MS..SLICE_NS + 10 * MS).contains(&longest),
        "{longest}"
    );
    assert!(matches!(shop.says(), Some(Message::Found(7, _))));
}
#[test]
fn a_changed_table_does_not_mix() {
    let mut shop = Shop::new(5_000, MS / 10);
    let q = shop.largest();
    let begin = |shop: &mut Shop, q: &Query| {
        shop.ask(7, 0, q);
        for _ in 0..3 {
            shop.turn()
        }
        assert_eq!(shop.says(), None)
    };
    // Other rows, also with only one other text.
    let changes: [fn(&mut Orders); 3] = [
        |o| o.totals[9] = 9_999,
        |o| o.totals.truncate(100),
        |o| o.first = "No. ".into(),
    ];
    for change in changes {
        begin(&mut shop, &q);
        shop.change(|orders| {
            change(orders);
            orders.version = Version::new()
        });
        let answer = shop.answer(7, &q).0;
        assert_eq!(answer.err(), Some(Refused::Changed));
        shop.change(|orders| {
            orders.totals = (1..=5_000).collect();
            orders.version = Version::new()
        });
    }
    // The person sorts them, or a row is selected. That is no change, and no row is met twice or never.
    begin(&mut shop, &q);
    shop.change(|orders| {
        orders.totals.reverse();
        orders.keys.reverse();
    });
    shop.picked.set(Picked {
        keys: [3].into(),
        ..Picked::default()
    });
    let found = shop.answer(7, &q).0.unwrap();
    assert_eq!((found.walked, found.matching), (5_000, 5_000));
    assert_eq!(
        (found.totals[0].sum, found.shares_first),
        (Some(12_502_500), 1)
    );
    // The table went away, or into a private part.
    for (place, why) in [
        ((false, false), Refused::NoTable),
        ((true, true), Refused::Private),
    ] {
        // It has another number when it comes back.
        let q = shop.largest();
        begin(&mut shop, &q);
        shop.place.set(place);
        assert_eq!(shop.answer(7, &q).0.err(), Some(why));
        assert_eq!(shop.refused(&q), why);
        shop.place.set((true, false));
    }
}
#[test]
fn a_search_off_the_desktop_ends() {
    let mut shop = Shop::new(5_000, MS / 10);
    let q = shop.largest();
    let hidden = Shown {
        on_desk: false,
        ..SHOWN
    };
    // Before it begins.
    shop.shown = hidden;
    shop.ask(6, 0, &q);
    assert_eq!(shop.says(), failed(6, ReadError::NotNow));
    assert_eq!(shop.finding.deadline(), u64::MAX);
    shop.shown = SHOWN;
    // In the middle, though it comes back before the next turn.
    shop.ask(7, 0, &q);
    shop.turn();
    shop.finding.hidden(9);
    shop.turn();
    assert!(shop.says().is_none());
    shop.finding.hidden(4);
    assert_eq!(shop.finding.deadline(), 0);
    shop.turn();
    assert_eq!(shop.says(), failed(7, ReadError::NotNow));
    assert_eq!((shop.says(), shop.finding.deadline()), (None, u64::MAX));
    // And without a word of it.
    shop.ask(8, 0, &q);
    shop.turn();
    shop.shown = hidden;
    shop.turn();
    assert_eq!(shop.says(), failed(8, ReadError::NotNow));
    shop.shown = SHOWN;
    // What was found is not told any further.
    let all = Query {
        keep: true,
        ..q.clone()
    };
    for forget in [true, false] {
        shop.ask(9, 0, &all);
        while shop.finding.walk.is_some() {
            shop.turn()
        }
        assert!(matches!(shop.says(), Some(Message::Found(9, _))));
        assert!(shop.finding.kept.is_some());
        let why = if forget {
            shop.finding.hidden(4);
            ReadError::NoAnswer
        } else {
            shop.shown = hidden;
            ReadError::NotNow
        };
        shop.ask(9, 1, &all);
        assert_eq!(shop.says(), failed(9, why));
        assert_eq!(shop.finding.deadline(), u64::MAX);
        shop.shown = SHOWN;
    }
    // Nor if its first part was made and did not go out yet, and nor a later one. Each question still has one
    // answer.
    for part in [0, 1] {
        shop.ask(12, 0, &all);
        while shop.finding.walk.is_some() {
            shop.turn()
        }
        if part == 1 {
            assert!(matches!(shop.says(), Some(Message::Found(12, _))));
            shop.ask(12, 1, &all)
        }
        shop.finding.hidden(9);
        assert!(matches!(
            shop.finding.say.front(),
            Some((4, Message::Found(12, _)))
        ));
        shop.finding.hidden(4);
        assert_eq!(shop.says(), failed(12, ReadError::NotNow));
        assert_eq!((shop.says(), shop.finding.deadline()), (None, u64::MAX));
    }
    // The window closes, or the app is about to end.
    shop.ask(10, 0, &q);
    shop.finding.turn([], false, || 0);
    assert_eq!(shop.says(), failed(10, ReadError::Gone));
    shop.ask(11, 0, &q);
    let windows = [Target::new(&mut shop.scene, 1, (104, 4), SHOWN)];
    shop.finding.turn(windows, true, || 0);
    assert_eq!(shop.says(), failed(11, ReadError::Gone));
}
#[test]
fn two_and_a_half_seconds_are_told() {
    // Ten seconds for all rows.
    let mut shop = Shop::new(5_000, 2 * MS);
    let q = shop.largest();
    let start = shop.clock.get();
    let found = shop.find(&q);
    let took = shop.clock.get() - start;
    assert!((SEARCH_NS..SEARCH_NS + 40 * MS).contains(&took), "{took}");
    assert!(!found.complete && found.walked < 1_300 && found.walked > 1_000);
    // No largest one of a part of them.
    assert!(found.rows.is_empty() && found.totals.is_empty() && found.shares_first == 0);
}
#[test]
fn a_new_search_ends_the_one_before() {
    let mut shop = Shop::new(5_000, MS / 10);
    let q = shop.largest();
    shop.ask(7, 0, &q);
    shop.turn();
    shop.ask(8, 0, &q);
    assert_eq!(shop.says(), failed(7, ReadError::NoAnswer));
    assert!(shop.answer(8, &q).0.is_ok());
    // Parts belong to their question, and there are no more than there are. While it is looked for there are
    // none.
    let all = Query { keep: true, ..q };
    for wrong in [(9, u16::MAX), (8, 1)] {
        shop.ask(9, 0, &all);
        while shop.finding.walk.is_some() {
            shop.turn()
        }
        assert!(matches!(shop.says(), Some(Message::Found(9, _))));
        shop.ask(wrong.0, wrong.1, &all);
        assert_eq!(shop.says(), failed(wrong.0, ReadError::NoAnswer));
    }
    // What nobody fetches is gone after two seconds.
    shop.ask(9, 0, &all);
    while shop.finding.walk.is_some() {
        shop.turn()
    }
    shop.says();
    let until = shop.clock.get() + 2_000 * MS;
    assert_eq!(shop.finding.deadline(), until);
    shop.finding.expire(until - 1);
    assert_eq!(shop.finding.deadline(), until);
    shop.finding.expire(until);
    assert_eq!(shop.finding.deadline(), u64::MAX);
}
#[test]
fn a_private_column_is_no_column() {
    let mut shop = Shop::new(100, 0);
    let q = shop.largest();
    let found = shop.find(&Query {
        keep: true,
        ..q.clone()
    });
    let names: Vec<_> = found.columns.iter().map(|c| &*c.name).collect();
    assert_eq!(names, ["Order", "Total"]);
    let mut cells = found.rows.iter().flatten();
    assert!(cells.all(|cell| cell.text != "secret"));
    // The number after the last one, and one of nothing. The table itself is none either.
    let last = shop.number(Role::Header, "Total");
    for column in [last + 1, last + 2, q.table, u64::MAX] {
        let by = Query {
            sort: Some((By::Column(column), true)),
            ..q.clone()
        };
        assert_eq!(shop.refused(&by), Refused::NoColumn(column));
    }
    let none = Query { table: 9_999, ..q };
    assert_eq!(shop.refused(&none), Refused::NoTable);
}
/// With no column to tell there is nothing that could be a row.
#[test]
fn a_table_that_tells_no_column_is_not_searched() {
    let mut shop = Shop::new(100, 0);
    let q = Query {
        table: shop.number(Role::Table, "Orders"),
        first: 2,
        ..Query::default()
    };
    shop.none.set(true);
    shop.ask(7, 0, &q);
    while shop.finding.walk.is_some() {
        shop.turn()
    }
    assert_eq!(shop.says(), failed(7, ReadError::NotDescribed));
}
#[test]
fn a_question_that_has_no_answer_is_refused_in_one_go() {
    let mut shop = Shop::new(100, 0);
    let number = shop.number(Role::Header, "Order");
    let q = shop.largest();
    let above = Query {
        filters: vec![Filter {
            column: number,
            test: Test::Above,
            value: Value::Amount(7, Worth::default()),
        }],
        ..q.clone()
    };
    assert_eq!(shop.refused(&above), Refused::NoWorth(number));
    let letters = Query {
        sort: Some((By::Column(number), false)),
        ..q
    };
    assert_eq!(shop.refused(&letters), Refused::Letters(number));
}
#[test]
fn no_row_is_in_a_debug_line() {
    let mut shop = Shop::new(100, 0);
    let mut q = shop.largest();
    q.filters.push(Filter {
        column: shop.number(Role::Header, "Order"),
        test: Test::Contains,
        value: Value::Text("heron".into()),
    });
    let line = format!("{:?} {q:?}", Message::Find(7, 4, 0, q.clone()));
    q.filters.clear();
    shop.ask(7, 0, &q);
    while shop.finding.walk.is_some() {
        shop.turn()
    }
    let line = format!("{line} {:?}", shop.finding.say());
    for secret in ["heron", "226", "Total"] {
        assert!(!line.contains(secret), "{line}")
    }
}
/// No test on the host runs the loops, so this reads them.
#[test]
fn a_search_goes_on_only_when_nothing_waits() {
    let one_line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let main = one_line(include_str!("../../runtime.rs"));
    let wait = main.split("pub(super) fn wait(").nth(1).unwrap();
    let place = |line: &str| {
        assert_eq!(main.matches(line).count(), 1, "{line}");
        wait.find(line).unwrap()
    };
    let steps = [
        "self.finding.expire(clock_get()); self.say_found();",
        "if let Some(turn) = self.clipboard.next(scene, clock_get()) {",
        "if let Some(event) = w.poll()? { return Ok(self.arrived(event, scene)); }",
        "let Some(key) = self.events.wait(until)? else {",
        "self.search(main, app.prepared()); return Ok(None); };",
        "Some(Message::Find(serial, window, part, query)) => {",
        "self.find(asked, query, None, main, ending)",
        "Some(Message::FindWithKeys(serial, surface, part, query)) => {",
        "self.find(asked, query, Some(surface), main, ending)",
    ];
    assert!(steps.map(place).is_sorted());
    // Else it would never be woken for the next slice, and a hidden window would go on.
    for line in [
        "self.finding.deadline(),",
        "if self.roots.values().any(|r| r.surface.has_more()) { return; }",
        "let _ = desktop.enable_finding();",
    ] {
        assert_eq!(main.matches(line).count(), 1, "{line}")
    }
}
