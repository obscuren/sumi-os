//! Short names belong to live rows of the page sent to the model.
use super::*;
use sumi_exchange::find::PageKeys;

const KEY: u64 = 9_876_543_210;

fn page(
    query: Query,
    steps: usize,
    key: impl FnMut(usize) -> Option<u64>,
) -> (find::Answer, PageKeys) {
    let place = |column| (0..3).find(|at| id(*at) == column);
    let mut engine = Engine::new(query, &BOOK, &place).unwrap();
    engine.step(&BOOK, steps).unwrap();
    let (found, keys) = engine.end_with_keys(key);
    (Ok(found), keys)
}

fn row(window: usize, key: u64) -> Target {
    Target {
        window,
        spot: Spot {
            node: TABLE,
            key: Some(key),
        },
    }
}

#[test]
fn two_orders_for_the_same_customer_keep_their_names_when_the_page_reverses() {
    let (tables, mut names, _) = looked([&BOOK.window(), &BOOK.window()]);
    let table = names
        .of(Target {
            window: 1,
            spot: Spot {
                node: TABLE,
                key: None,
            },
        })
        .unwrap();
    let mut kept = Kept::default();
    let mut request = asked(
        &table,
        r#","where":[{"column":"Customer","test":"is","value":"West Print"}],"sort":"Order","first":2,"skip":1,"keep":true"#,
    );
    // Neither row was visible. The table numbers of the two windows are identical.
    let (_, query) = tables.query(&request, &names).unwrap();
    let answer = page(query, usize::MAX, |at| Some(KEY + at as u64));
    assert_eq!(answer.1.as_slice(), [Some(KEY + 6), Some(KEY + 11)]);
    let Outcome::Kept { text, name, .. } =
        names
            .for_call(2)
            .found(&tables, &request, answer, &k7qd(), &mut kept)
    else {
        panic!()
    };
    assert!(!text.contains("987654"));
    let rows: Vec<_> = text.lines().filter(|line| line.starts_with("  ")).collect();
    assert_eq!(names.of(row(1, KEY + 6)), None);
    names.sent(2, &text);
    let a = names.of(row(1, KEY + 6)).unwrap();
    let b = names.of(row(1, KEY + 11)).unwrap();
    assert_eq!(
        rows,
        [
            format!(r#"  "1046" "West Print" "€ 240.00" {a}"#),
            format!(r#"  "1051" "West Print" "€ 1,310.00" {b}"#),
        ]
    );
    assert_ne!(a, b);
    assert_eq!(names.of(row(1, KEY + 1)), None);
    let reply = crate::read(&format!("West Print {b}, West Print {a}"), &names, true);
    assert_eq!(reply.marks, [row(1, KEY + 11), row(1, KEY + 6)]);
    assert_eq!(&reply.text[reply.spans[0].range.clone()], "West Print");
    // A later search in the retained rows has neither keys nor aliases.
    assert_eq!(kept.get(&name).unwrap().len(), 1_000);
    let saved = kept
        .find(&asked(&name, r#","skip":1,"first":2"#), &k7qd())
        .unwrap();
    assert_eq!(
        &lines(saved)[3..],
        [
            r#"  "1046" "West Print" "€ 240.00""#,
            r#"  "1051" "West Print" "€ 1,310.00""#,
        ]
    );
    request.keep = false;
    request.down = true;
    request.skip = 997;
    let (_, query) = tables.query(&request, &names).unwrap();
    let reversed = page(query, usize::MAX, |at| Some(KEY + at as u64));
    let result = names
        .for_call(3)
        .found(&tables, &request, reversed, &k7qd(), &mut kept);
    assert_eq!(&lines(result)[3..], [rows[1], rows[0]]);
}

#[test]
fn a_filter_cannot_make_a_known_duplicate_key_unique() {
    let mut snapshot = BOOK.window();
    for at in 0..2 {
        snapshot.nodes.push(Node {
            key: Some(KEY),
            cells: vec![
                (1040 + at).to_string(),
                ["Ink & Co", "West Print"][at].into(),
            ],
            ..Node::new(50 + at as u64, Some(TABLE), Role::Row)
        });
    }
    assert_eq!(snapshot.check(), Ok(()));
    let (tables, mut names, table) = looked([&snapshot, &BOOK.window()]);
    let request = asked(
        &table,
        r#","where":[{"column":"Customer","test":"is","value":"West Print"}],"sort":"Order","first":2"#,
    );
    let (_, query) = tables.query(&request, &names).unwrap();
    let answer = page(query, usize::MAX, |at| {
        Some(if at < 2 { KEY } else { KEY + at as u64 })
    });
    assert_eq!(answer.1.as_slice(), [Some(KEY), Some(KEY + 6)]);
    let Outcome::Good(text) =
        names
            .for_call(2)
            .found(&tables, &request, answer, &k7qd(), &mut Kept::default())
    else {
        panic!()
    };
    names.sent(2, &text);
    assert!(text.contains("1041") && text.contains("1046"));
    assert_eq!(names.of(row(0, KEY)), None, "{text}");
    assert!(names.of(row(0, KEY + 6)).is_some());

    // A key belongs to a table in one particular window.
    let other = names
        .of(Target {
            window: 1,
            spot: Spot {
                node: TABLE,
                key: None,
            },
        })
        .unwrap();
    let request = asked(&other, r#","first":1"#);
    let (_, query) = tables.query(&request, &names).unwrap();
    let answer = page(query, usize::MAX, |_| Some(KEY));
    let Outcome::Good(text) =
        names
            .for_call(3)
            .found(&tables, &request, answer, &k7qd(), &mut Kept::default())
    else {
        panic!()
    };
    names.sent(3, &text);
    assert!(names.of(row(1, KEY)).is_some());
    assert_eq!(names.of(row(0, KEY)), None);
}

#[test]
fn separate_pages_cannot_give_two_orders_the_same_name() {
    use sumi_exchange::semantics::{Bounds, Item, Subject};
    for selected in [true, false] {
        let mut s = BOOK.window();
        for node in &mut s.nodes[..2] {
            node.bounds = Some(Bounds {
                x: 0,
                y: 0,
                w: 200,
                h: 100,
            });
        }
        if selected {
            let item = |value: &str| Item {
                key: KEY,
                thing: None,
                cells: vec![("Order".into(), value.into())],
            };
            s.subject = Subject::Items {
                node: TABLE,
                total: 2,
                items: vec![item("1040"), item("1041")],
            };
        } else {
            // Neither offscreen row will survive a short rendering.
            for id in [50, 51] {
                s.nodes.push(Node {
                    key: Some(KEY),
                    ..Node::new(id, Some(TABLE), Role::Row)
                });
            }
        }
        s.nodes.extend((100..122).map(|id| Node {
            value: Some("away".repeat(240)),
            ..Node::new(id, Some(1), Role::Text)
        }));
        assert_eq!(s.check(), Ok(()));
        let mut names = Names::begin(&["why?"], &mut || *b"abc").unwrap();
        let mut tables = Tables::default();
        tables.seen(0, &s);
        let text = names
            .for_call(1)
            .look_with_rows("Shop", "Orders", 0, &s, &k7qd(), &[]);
        assert!(text.contains("(cut short)") && !text.contains("away"));
        names.sent(1, &text);
        assert_eq!(names.of(row(0, KEY)), None);
        let table = names
            .of(Target {
                window: 0,
                spot: Spot {
                    node: TABLE,
                    key: None,
                },
            })
            .unwrap();
        for skip in [0u16, 1] {
            let request = asked(&table, &format!(r#","first":1,"skip":{skip}"#));
            let (_, query) = tables.query(&request, &names).unwrap();
            let answer = page(query, usize::MAX, |_| Some(KEY));
            assert_eq!(answer.1.as_slice(), [Some(KEY)]);
            let plain = tables.found(
                &request,
                answer.0.clone(),
                &names,
                &k7qd(),
                &mut Kept::default(),
            );
            let result = names.for_call(2 + skip).found(
                &tables,
                &request,
                answer,
                &k7qd(),
                &mut Kept::default(),
            );
            let (Outcome::Good(text), Outcome::Good(expected)) = (result, plain) else {
                panic!()
            };
            assert!(text.contains(&format!("\"{}\"", 1040 + skip)));
            assert_eq!(text, expected);
            names.sent(2 + skip, &text);
            assert_eq!(names.of(row(0, KEY)), None);
        }
    }
}

// Orders 1040 and 1041 share a key. Scrolling changes only which rows are in view.
fn order_key(at: usize) -> Option<u64> {
    Some(if at < 2 { KEY } else { KEY + at as u64 })
}

fn reread(
    tables: &mut Tables,
    names: &mut Names,
    call: u16,
    window: usize,
    shown: &[usize],
) -> String {
    use sumi_exchange::semantics::Bounds;
    let mut s = BOOK.window();
    s.surface.window += window as u64;
    s.nodes.extend(shown.iter().map(|&at| Node {
        key: order_key(at),
        cells: (0..3).map(|column| BOOK.cell(at, column).text).collect(),
        ..Node::new(50 + at as u64, Some(TABLE), Role::Row)
    }));
    for node in &mut s.nodes {
        node.bounds = Some(Bounds {
            x: 0,
            y: 0,
            w: 200,
            h: 100,
        });
    }
    s.check().unwrap();
    tables.seen(window, &s);
    let text = names
        .for_call(call)
        .look_with_rows("Shop", "Orders", window, &s, &k7qd(), &[]);
    names.sent(call, &text);
    text
}

fn sorted_page(tables: &Tables, names: &mut Names, call: u16, first: usize) -> String {
    let table = names
        .of(Target {
            window: 0,
            spot: Spot {
                node: TABLE,
                key: None,
            },
        })
        .unwrap();
    let request = asked(
        &table,
        &format!(r#","sort":"Order","skip":1,"first":{first}"#),
    );
    let (_, query) = tables.query(&request, names).unwrap();
    let answer = page(query, usize::MAX, order_key);
    assert_eq!(answer.1.as_slice()[0], Some(KEY));
    let Outcome::Good(text) =
        names
            .for_call(call)
            .found(tables, &request, answer, &k7qd(), &mut Kept::default())
    else {
        panic!()
    };
    text
}

#[test]
fn scrolling_one_duplicate_out_of_view_cannot_name_the_other_in_a_search() {
    let mut tables = Tables::default();
    let mut names = Names::begin(&[], &mut || *b"abc").unwrap();
    reread(&mut tables, &mut names, 1, 0, &[0, 1]);
    assert_eq!(names.of(row(0, KEY)), None);
    reread(&mut tables, &mut names, 2, 0, &[2]);
    let narrow = reread(&mut tables, &mut names, 3, 0, &[1]);
    let result = sorted_page(&tables, &mut names, 4, 1);
    names.sent(4, &result);
    let plain = "  \"1041\" \"West Print\" \"€ 310.00\"\n";
    assert!(
        narrow.contains(plain) && result.contains(plain),
        "{narrow}\n{result}"
    );
    assert_eq!(names.of(row(0, KEY)), None);
}

#[test]
fn a_newly_visible_duplicate_retires_both_sent_and_pending_search_names() {
    let mut tables = Tables::default();
    let mut names = Names::begin(&[], &mut || *b"abc").unwrap();
    reread(&mut tables, &mut names, 1, 1, &[1]);
    let other = names.of(row(1, KEY)).unwrap();
    reread(&mut tables, &mut names, 2, 0, &[3]);
    let result = sorted_page(&tables, &mut names, 3, 1);
    names.sent(3, &result);
    let old = names.of(row(0, KEY)).unwrap();
    let answer = format!("1041 {old}, 1041 {other}");
    assert_eq!(
        crate::read(&answer, &names, true).marks,
        [row(0, KEY), row(1, KEY)]
    );

    let pending = sorted_page(&tables, &mut names, 4, 2);
    assert!(pending.contains(&format!(" {old}\n")));
    assert_eq!(names.of(row(0, KEY + 2)), None);
    reread(&mut tables, &mut names, 5, 0, &[0, 1]);
    assert_eq!(crate::read(&answer, &names, true).marks, [row(1, KEY)]);
    names.sent(4, &pending);
    let good = names.of(row(0, KEY + 2)).unwrap();
    let reply = crate::read(&format!("{answer}, 1042 {good}"), &names, true);
    assert_eq!(reply.marks, [row(1, KEY), row(0, KEY + 2)]);
    assert!(reply.text.contains(&old));
}

#[test]
fn a_duplicate_selection_without_a_table_still_rules_out_a_later_search_key() {
    use sumi_exchange::semantics::{Item, Subject};
    let mut cut = BOOK.window();
    cut.nodes.truncate(1);
    cut.cut_short = true;
    cut.subject = Subject::Items {
        node: TABLE,
        total: 2,
        items: vec![
            Item {
                key: KEY,
                ..Item::default()
            };
            2
        ],
    };
    cut.check().unwrap();
    // A window can be refreshed without another listing for the model.
    for silent in [true, false] {
        let mut tables = Tables::default();
        let mut names = Names::begin(&[], &mut || *b"abc").unwrap();
        reread(&mut tables, &mut names, 1, 0, &[3]);
        let pending = sorted_page(&tables, &mut names, 2, 1);
        tables.seen(0, &cut);
        if silent {
            names.observe_rows(0, &cut);
        } else {
            let text = names
                .for_call(3)
                .look("Shop", "Orders", 0, &cut, &k7qd(), &[]);
            names.sent(3, &text);
        }
        names.sent(2, &pending);
        assert_eq!(names.of(row(0, KEY)), None);
        reread(&mut tables, &mut names, 4, 0, &[1]);
        let page = sorted_page(&tables, &mut names, 5, 2);
        names.sent(5, &page);
        assert_eq!(names.of(row(0, KEY)), None);
        assert!(names.of(row(0, KEY + 2)).is_some());
    }
}

#[test]
fn missing_duplicate_and_empty_rows_get_no_name_but_zero_is_a_key() {
    let (tables, mut names, table) = looked([&BOOK.window()]);
    let request = asked(&table, r#","first":5"#);
    let (_, query) = tables.query(&request, &names).unwrap();
    let keys = [Some(0), None, Some(KEY), Some(KEY), Some(KEY + 1)];
    let (mut answer, keys) = page(query, usize::MAX, |at| keys[at]);
    for cell in &mut answer.as_mut().unwrap().rows[4] {
        cell.text = " \u{200b}".into();
    }
    let Outcome::Good(text) = names.for_call(2).found(
        &tables,
        &request,
        (answer, keys),
        &k7qd(),
        &mut Kept::default(),
    ) else {
        panic!()
    };
    names.sent(2, &text);
    let first = names.of(row(0, 0)).unwrap();
    assert!(text.contains(&format!("\"€ 64.50\" {first}\n")));
    assert_eq!(
        names.get(2).unwrap().labels,
        ["1040", "Ink & Co", "€ 64.50"]
    );
    assert_eq!(text.matches('@').count(), 1);
    assert_eq!(names.of(row(0, KEY)), None);
    assert_eq!(names.of(row(0, KEY + 1)), None);
}

#[test]
fn only_a_complete_live_page_with_matching_slots_can_name_rows() {
    let (tables, mut names, table) = looked([&BOOK.window()]);
    let two = asked(&table, r#","first":2"#);
    let (_, query) = tables.query(&two, &names).unwrap();
    let full = || page(query.clone(), usize::MAX, |at| Some(KEY + at as u64));
    let (answer, _) = full();
    let partial = page(query.clone(), 2, |_| None).0;
    assert_eq!(partial.as_ref().unwrap().rows.len(), 2);
    let groups = asked(&table, r#","group":"Customer","first":2"#);
    let (_, group_query) = tables.query(&groups, &names).unwrap();
    let grouped = page(group_query, usize::MAX, |_| None).0;
    let one = asked(&table, r#","first":1"#);
    let (_, one_query) = tables.query(&one, &names).unwrap();
    let (_, short) = page(one_query, usize::MAX, |_| Some(KEY));
    let totals = asked(&table, r#","skip":5000"#);
    let (_, total_query) = tables.query(&totals, &names).unwrap();
    let summary = page(total_query, usize::MAX, |_| None).0;
    for (request, answer, keys) in [
        (&two, answer.clone(), PageKeys::default()),
        (&two, answer.clone(), short),
        (&two, partial, full().1),
        (&groups, grouped, full().1),
        (&totals, summary, full().1),
        (&two, Err(Refused::Private), full().1),
        (&two, Err(Refused::Changed), full().1),
        (&one, answer, full().1),
    ] {
        let plain = tables.found(
            request,
            answer.clone(),
            &names,
            &k7qd(),
            &mut Kept::default(),
        );
        let result = names.for_call(2).found(
            &tables,
            request,
            (answer, keys),
            &k7qd(),
            &mut Kept::default(),
        );
        assert_eq!(result, plain);
    }
}

#[test]
fn only_an_issued_table_can_name_results() {
    let mut names = Names::begin(&[], &mut || *b"abc").unwrap();
    let mut tables = Tables::default();
    let snapshot = BOOK.window();
    tables.seen(0, &snapshot);
    let look = names
        .for_call(1)
        .look("Shop", "Orders", 0, &snapshot, &k7qd(), &[]);
    let table = look
        .split_once("table ")
        .unwrap()
        .1
        .split_whitespace()
        .next()
        .unwrap();
    let request = asked(table, r#","first":1"#);
    let mut kept = Kept::default();
    let answer = || {
        page(
            Query {
                table: TABLE,
                first: 1,
                ..Query::default()
            },
            usize::MAX,
            |_| Some(KEY),
        )
    };
    let guessed = names
        .for_call(2)
        .found(&tables, &request, answer(), &k7qd(), &mut kept);
    assert!(told(guessed).contains("no name that was given"));
    names.sent(1, &look);
    let Outcome::Good(text) =
        names
            .for_call(3)
            .found(&tables, &request, answer(), &k7qd(), &mut kept)
    else {
        panic!()
    };
    names.sent(3, &text);
    let alias = names.of(row(0, KEY)).unwrap();
    let wrong = asked(&alias, r#","first":1"#);
    let row_as_table = names
        .for_call(4)
        .found(&tables, &wrong, answer(), &k7qd(), &mut kept);
    assert!(told(row_as_table).contains("is no table"));
}

#[test]
fn only_whole_row_lines_surviving_both_cuts_issue_names() {
    let (tables, mut names, table) = looked([&BOOK.window()]);
    let request = asked(&table, r#","first":50"#);
    let (_, query) = tables.query(&request, &names).unwrap();
    let (mut answer, keys) = page(query, usize::MAX, |at| Some(KEY + at as u64));
    let guessed = format!("{}3", table.trim_end_matches('1'));
    let rows = &mut answer.as_mut().unwrap().rows;
    for row in rows.iter_mut() {
        row[1].text = "中".repeat(300);
    }
    rows[0][1].text.push_str(&format!("\n\" {guessed}"));
    let Outcome::Good(text) = names.for_call(2).found(
        &tables,
        &request,
        (answer, keys),
        &k7qd(),
        &mut Kept::default(),
    ) else {
        panic!()
    };
    assert!(text.len() <= RESULT && text.ends_with("\n… cut here\nEnd of this part K7QD."));
    let sent = cut(&text, 1_500);
    assert!(sent.contains(&guessed));
    assert_eq!(
        sent.lines().filter(|line| line.starts_with("  ")).count(),
        1
    );
    let mut full = names.clone();
    full.sent(2, &text);
    names.sent(2, &sent);
    names.sent(2, &text);
    let shown = text.lines().filter(|line| line.starts_with("  ")).count() as u64;
    assert!((2..50).contains(&shown));
    for at in 0..50 {
        assert_eq!(full.of(row(0, KEY + at)).is_some(), at < shown);
        assert_eq!(names.of(row(0, KEY + at)).is_some(), at == 0);
    }
    assert_eq!(full.target(&guessed), Some(row(0, KEY + 1)));
    assert_eq!(names.target(&guessed), None);
}
