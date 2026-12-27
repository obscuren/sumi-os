//! Search replies with optional keys for the live page.
use super::*;

struct Orders;
impl Rows for Orders {
    fn len(&self) -> usize {
        4
    }
    fn columns(&self) -> Vec<FoundColumn> {
        vec![named("Customer", None)]
    }
    fn cell(&self, at: usize, _: usize) -> Cell {
        cell(["West Print", "Ink", "West Print", "Office"][at], None)
    }
}
fn lookup() -> Query {
    Query {
        table: 15,
        first: 2,
        skip: 2,
        sort: Some((By::Column(2), false)),
        ..Query::default()
    }
}
fn orders(q: &Query, west: [Option<u64>; 2]) -> (Answer, PageKeys) {
    let mut engine = Engine::new(q.clone(), &Orders, &|id| (id == 2).then_some(0)).unwrap();
    while !engine.step(&Orders, 1).unwrap() {}
    let (found, keys) = engine.end_with_keys(|at| [west[0], Some(2003), west[1], Some(8000)][at]);
    (Ok(found), keys)
}
fn receive(reader: &mut KeyedAssembler, parts: &[Vec<u8>]) -> (Answer, PageKeys) {
    let (last, rest) = parts.split_last().unwrap();
    for part in rest {
        assert!(reader.push(part).unwrap().is_none());
    }
    reader.push(last).unwrap().unwrap()
}
fn plain(q: &Query, answer: &Answer, keys: &PageKeys) {
    let sent = parts_with_keys(answer, keys, q).unwrap();
    assert_eq!(sent, parts(answer).unwrap());
    let (got, page) = receive(&mut KeyedAssembler::new(q).unwrap(), &sent);
    assert_eq!(&got, answer);
    assert!(page.as_slice().is_empty());
}
/// An unchecked prefix, including combinations the sender must refuse.
fn extended(answer: &Answer, prefix: &[u8]) -> Vec<u8> {
    let mut wire = parts(answer).unwrap();
    assert_eq!(wire.len(), 1);
    let mut part = wire.remove(0);
    part[..4].copy_from_slice(b"SFA2");
    part.splice(8..8, prefix.iter().copied());
    part
}

#[test]
fn identical_customers_have_distinct_keys_only_on_the_requested_page() {
    for keep in [false, true] {
        let q = Query { keep, ..lookup() };
        let (answer, _) = orders(&q, [None, None]);
        let found = answer.as_ref().unwrap();
        assert_eq!(found.rows.len(), if keep { 4 } else { 2 });
        assert_eq!(found.page(&q), vec![vec![cell("West Print", None)]; 2]);
        let ordinary = parts(&answer).unwrap();
        if !keep {
            assert_eq!(ordinary[0].len(), 94);
        }
        for expected in [
            [Some(4711), Some(1045)],
            [Some(1045), Some(4711)],
            [None, Some(0)],
            [Some(u64::MAX), None],
        ] {
            let (same, keys) = orders(&q, expected);
            assert_eq!(same, answer);
            let sent = parts_with_keys(&same, &keys, &q).unwrap();
            let mut prefix = vec![2];
            for key in expected {
                prefix.push(key.is_some() as u8);
                prefix.extend(key.into_iter().flat_map(u64::to_le_bytes));
            }
            assert_eq!(sent, [extended(&answer, &prefix)]);
            assert!(read(&sent).is_err());
            let (got, page) = receive(&mut KeyedAssembler::new(&q).unwrap(), &sent);
            assert_eq!(page.as_slice(), expected);
            assert_eq!(parts(&got).unwrap(), ordinary);
            assert_eq!(parts_with_keys(&got, &page, &q).unwrap(), sent);
            assert!(!format!("{got:?} {page:?}").contains("4711"));
        }
    }
}

#[test]
fn a_reply_without_a_live_page_stays_plain() {
    let q = lookup();
    for west in [[None, None], [Some(0), Some(0)]] {
        let (answer, keys) = orders(&q, west);
        plain(&q, &answer, &keys);
        // A caller with only a transformed or saved set has no keys at all.
        plain(&q, &answer, &PageKeys::default());
    }
    let grouped = Query {
        group: Some((2, None)),
        skip: 0,
        sort: None,
        ..lookup()
    };
    let totals = Query {
        first: 0,
        ..lookup()
    };
    let partial = Query {
        sort: None,
        skip: 0,
        ..lookup()
    };
    let mut engine = Engine::new(partial.clone(), &Orders, &|_| None).unwrap();
    assert!(!engine.step(&Orders, 2).unwrap());
    let stopped = engine.end();
    assert!(!stopped.complete && stopped.rows.len() == 2);
    let bogus = PageKeys(vec![Some(0), None]);
    for (q, answer) in [
        (&q, Err(Refused::Changed)),
        (&grouped, orders(&grouped, [None, None]).0),
        (&totals, orders(&totals, [None, None]).0),
        (&partial, Ok(stopped)),
    ] {
        plain(q, &answer, &PageKeys::default());
        assert!(parts_with_keys(&answer, &bogus, q).is_err());
        let forged = extended(&answer, &[2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert!(KeyedAssembler::new(q).unwrap().push(&forged).is_err());
    }
}

#[test]
fn both_formats_have_to_answer_the_original_question() {
    let q = lookup();
    let (answer, keys) = orders(&q, [Some(0), None]);
    let invalid = Query {
        first: PAGE + 1,
        ..lookup()
    };
    assert!(KeyedAssembler::new(&invalid).is_err());
    assert!(parts_with_keys(&answer, &keys, &invalid).is_err());
    let other = Query {
        first: 1,
        ..lookup()
    };
    for page in [keys, PageKeys::default()] {
        assert!(parts_with_keys(&answer, &page, &other).is_err());
        let sent = parts_with_keys(&answer, &page, &q).unwrap();
        assert!(KeyedAssembler::new(&other).unwrap().push(&sent[0]).is_err());
    }
    let wrong = Err(Refused::NoColumn(3));
    assert!(parts_with_keys(&wrong, &PageKeys::default(), &q).is_err());
    let mut reader = KeyedAssembler::new(&q).unwrap();
    assert!(reader.push(&parts(&wrong).unwrap()[0]).is_err());
    plain(&q, &Err(Refused::NoColumn(2)), &PageKeys::default());
}

#[test]
fn invalid_slots_and_trailing_or_missing_bytes_discard_the_reply() {
    let q = lookup();
    let (answer, keys) = orders(&q, [Some(0), Some(1)]);
    let mut reader = KeyedAssembler::new(&q).unwrap();
    let mut renamed = parts(&answer).unwrap().remove(0);
    renamed[..4].copy_from_slice(b"SFA2");
    assert!(Assembler::new().push(&renamed).is_err());
    renamed[..4].copy_from_slice(b"SFA3");
    assert!(reader.push(&renamed).is_err());
    for keys in [vec![Some(0)], vec![Some(0), None, None], vec![Some(0); 2]] {
        assert!(parts_with_keys(&answer, &PageKeys(keys), &q).is_err());
    }
    for bad in [
        vec![0],
        vec![2, 0, 0],
        vec![2, 2, 0],
        vec![1, 1, 0, 0, 0, 0, 0, 0, 0, 0],
        vec![3, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    ] {
        assert!(reader.push(&extended(&answer, &bad)).is_err());
    }
    for count in [51, 255] {
        assert!(matches!(
            reader.push(&extended(&answer, &[count])),
            Err(Error::TooLarge)
        ));
    }
    let wire = parts_with_keys(&answer, &keys, &q).unwrap();
    let good = &wire[0];
    for cut in 0..good.len() {
        assert!(reader.push(&good[..cut]).is_err());
    }
    let mut bad = good.clone();
    bad[8 + 1 + 9 + 1] = 0; // Duplicate the first key.
    assert!(reader.push(&bad).is_err());
    let mut bad = good.clone();
    bad.push(0);
    assert!(reader.push(&bad).is_err());
    let mut bad = good.clone();
    bad[8 + 19 + 1] = 0; // Found claims no orders but gives two.
    assert!(reader.push(&bad).is_err());
    assert_eq!(receive(&mut reader, &wire).0, answer);
}

#[test]
fn a_key_can_cross_parts_but_versions_cannot_mix() {
    let q = lookup();
    let (answer, keys) = orders(&q, [Some(4711), Some(1045)]);
    let split = |wire: Vec<Vec<u8>>| {
        let mut a = wire[0][..14].to_vec();
        a[6] = 2;
        let mut b = a[..8].to_vec();
        b[4] = 1;
        b.extend(&wire[0][14..]);
        [a, b]
    };
    let keyed = split(parts_with_keys(&answer, &keys, &q).unwrap());
    let ordinary = split(parts(&answer).unwrap());
    let mut reader = KeyedAssembler::new(&q).unwrap();
    for (good, other) in [(&keyed, b"SFA1"), (&ordinary, b"SFA2")] {
        let [a, b] = good;
        let mut mixed = b.clone();
        mixed[..4].copy_from_slice(other);
        let mut count = b.clone();
        count[6] = 3;
        for bad in [&mixed, &count, a, &b[..8]] {
            assert!(reader.push(a).unwrap().is_none());
            assert!(!format!("{reader:?}").contains("103, 18")); // First bytes of 4711.
            assert!(reader.push(bad).is_err());
            assert!(reader.push(b).is_err());
        }
        let (got, page) = receive(&mut reader, good);
        assert_eq!(got, answer);
        if good == &keyed {
            assert_eq!(page.as_slice(), keys.as_slice());
        } else {
            assert!(page.as_slice().is_empty());
        }
    }
}

#[test]
fn one_byte_over_the_limit_drops_all_keys_and_keeps_every_cell() {
    let q = Query {
        table: 15,
        first: PAGE,
        skip: 900,
        keep: true,
        ..Query::default()
    };
    let keys = PageKeys((0..u64::from(PAGE)).map(Some).collect());
    let mut answer = Ok(Found {
        all: 1024,
        matching: 1024,
        walked: 1024,
        complete: true,
        kept: true,
        columns: Orders.columns(),
        rows: vec![vec![Cell::default()]; 1024],
        ..Found::default()
    });
    let empty = parts(&answer).unwrap()[0].len() - 8;
    let mut left = ROOM - empty - (1 + 9 * usize::from(PAGE));
    for row in &mut answer.as_mut().unwrap().rows {
        let n = left.min(CELL);
        row[0].text = "a".repeat(n);
        left -= n;
    }
    assert_eq!(left, 0);
    let mut wire = parts_with_keys(&answer, &keys, &q).unwrap();
    assert_eq!(wire.len(), PARTS);
    assert_eq!(wire.iter().map(Vec::len).sum::<usize>(), TOTAL);
    assert!(
        wire.iter()
            .all(|p| p.starts_with(b"SFA2") && p.len() <= PART)
    );
    let mut reader = KeyedAssembler::new(&q).unwrap();
    let (got, page) = receive(&mut reader, &wire);
    assert_eq!(got, answer);
    assert_eq!(page.as_slice(), keys.as_slice());
    let too_large = |reader: &mut KeyedAssembler, part: &[u8]| {
        assert!(matches!(reader.push(part), Err(Error::TooLarge)));
    };
    let mut first = wire[0].clone();
    first[6] += 1;
    too_large(&mut reader, &first);
    first[6] -= 1;
    first.push(0);
    too_large(&mut reader, &first);
    let mut last = wire.pop().unwrap();
    for part in wire {
        assert!(reader.push(&part).unwrap().is_none());
    }
    last.push(0);
    too_large(&mut reader, &last);
    last.pop();
    assert!(reader.push(&last).is_err());

    answer.as_mut().unwrap().rows.last_mut().unwrap()[0]
        .text
        .push('b');
    plain(&q, &answer, &keys);
    answer.as_mut().unwrap().rows.last_mut().unwrap()[0].text = "b".repeat(CELL);
    assert_eq!(parts_with_keys(&answer, &keys, &q), Err(Error::TooLarge));
}
