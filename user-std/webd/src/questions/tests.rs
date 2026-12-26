use super::*;

fn packet(txid: u32, write: impl FnOnce(&mut [u8]) -> Result<usize, Status>) -> Vec<u8> {
    let mut bytes = vec![0; sumi_proto::web::ASK_MAX];
    let len = write(&mut bytes).unwrap();
    bytes.truncate(len);
    set_txid(&mut bytes, txid).unwrap();
    bytes
}

fn ask() -> Vec<u8> {
    packet(17, |b| {
        Ask::Lookup {
            words: "private query".into(),
        }
        .encode(b)
    })
}

fn next(txid: u32) -> Vec<u8> {
    packet(txid, |b| Next.encode(b))
}

fn reply(acts: &[Act], connection: u64) -> &[u8] {
    let mut replies = acts.iter().filter_map(|act| match act {
        Act::Reply { conn, bytes } if *conn == connection => Some(bytes.as_slice()),
        _ => None,
    });
    let bytes = replies.next().unwrap();
    assert!(replies.next().is_none());
    bytes
}

fn check(acts: &[Act], connection: u64, request: &[u8], status: Status) {
    let bytes = reply(acts, connection);
    assert_eq!(bytes.len(), HEADER_LEN);
    assert_eq!(
        Header::decode(bytes).unwrap(),
        Header::decode(request).unwrap().reply(status)
    );
}

fn start(service: &mut Questions, conn: u64, uid: u32, now: Instant) -> Work {
    service.open(conn, uid).unwrap();
    let mut acts = service.request(conn, &ask(), false, now);
    check(&acts, conn, &ask(), OK);
    let Some(Act::Start(work)) = acts.pop() else {
        panic!("no worker")
    };
    work
}

fn part(acts: &[Act], connection: u64, txid: u32) -> Part {
    let bytes = reply(acts, connection);
    let header = Header::decode(bytes).unwrap();
    let part = Part::decode(bytes).unwrap();
    assert_eq!(
        header,
        Header {
            txid,
            ..Header::new(NEXT)
        }
    );
    part
}

#[test]
fn closing_cancels_and_a_worker_counts_until_it_ends() {
    let now = Instant::now();
    let mut service = Questions::default();
    let first = start(&mut service, 1, 1, now);
    let second = start(&mut service, 2, 1, now);
    assert!(service.request(1, &next(42), false, now).is_empty());
    let close = service.closed(1);
    assert!(matches!(
        &close[..],
        [Act::Break(_), Act::Log("webd: cancelled")]
    ));
    assert!(first.cancel.stopped());
    assert!(!second.cancel.stopped());
    service.open(3, 1).unwrap();
    check(&service.request(3, &ask(), false, now), 3, &ask(), BUSY);
    assert!(
        service
            .ended(1, Ok(("private text".into(), false)), now)
            .is_empty()
    );
    check(&service.request(3, &ask(), false, now), 3, &ask(), OK);
}

#[test]
fn two_for_a_user_and_four_in_all() {
    let now = Instant::now();
    let mut service = Questions::default();
    for (conn, uid) in [(1, 0), (2, 0), (3, 3), (4, 3)] {
        start(&mut service, conn, uid, now);
    }
    service.open(5, 4).unwrap();
    check(&service.request(5, &ask(), false, now), 5, &ask(), BUSY);
    service.ended(2, Err(Why::Offline), now);
    check(&service.request(5, &ask(), false, now), 5, &ask(), OK);
}

#[test]
fn idle_connections_also_have_a_bound() {
    let mut service = Questions::default();
    for uid in 0..2 {
        for n in 0..PER_USER {
            service
                .open((uid as usize * PER_USER + n) as u64, uid)
                .unwrap();
        }
        assert_eq!(service.open(99, uid), Err(BUSY));
    }
    assert_eq!(service.open(99, 9), Err(BUSY));
    service.closed(1);
    assert_eq!(service.open(99, 9), Ok(()));
}

#[test]
fn only_one_ask_and_one_outstanding_next() {
    let mut service = Questions::default();
    let now = Instant::now();
    service.open(1, 5).unwrap();
    check(
        &service.request(1, &next(1), false, now),
        1,
        &next(1),
        INVALID,
    );
    let mut bad = ask();
    bad.push(0);
    check(&service.request(1, &bad, false, now), 1, &bad, BAD_MESSAGE);
    check(
        &service.request(1, &ask(), true, now),
        1,
        &ask(),
        BAD_MESSAGE,
    );
    check(&service.request(1, &ask(), false, now), 1, &ask(), OK);
    assert!(service.request(1, &next(5), false, now).is_empty());
    check(&service.request(1, &ask(), false, now), 1, &ask(), INVALID);
    check(
        &service.request(1, &next(6), false, now),
        1,
        &next(6),
        INVALID,
    );
    let acts = service.ended(1, Ok((String::new(), false)), now);
    assert_eq!(part(&acts, 1, 5), Part::End { cut: false });
    check(
        &service.request(1, &next(7), false, now),
        1,
        &next(7),
        INVALID,
    );
    check(&service.request(1, &ask(), false, now), 1, &ask(), INVALID);
}

#[test]
fn every_text_part_has_whole_characters_and_the_last_says_cut() {
    let mut service = Questions::default();
    let now = Instant::now();
    start(&mut service, 1, 9, now);
    let text = "一".repeat(ANSWER_MAX / 3) + "a";
    assert_eq!(text.len(), ANSWER_MAX);
    let acts = service.ended(1, Ok((text.clone(), true)), now);
    assert!(matches!(&acts[..], [Act::Log("webd: answered")]));
    let mut received = String::new();
    for txid in 40..50 {
        let reply = service.request(1, &next(txid), false, now);
        match part(&reply, 1, txid) {
            Part::Text(piece) => {
                assert!(!piece.is_empty() && piece.len() <= TEXT_MAX);
                received.push_str(&piece);
            }
            Part::End { cut: true } => {
                assert_eq!(received, text);
                return;
            }
            _ => panic!("expected a cut text"),
        }
    }
    panic!("missing End");
}

#[test]
fn no_response_exceeds_the_whole_limit() {
    let mut service = Questions::default();
    let now = Instant::now();
    start(&mut service, 1, 1, now);
    service.ended(1, Ok(("x".repeat(ANSWER_MAX + 1), false)), now);
    assert_eq!(
        part(&service.request(1, &next(1), false, now), 1, 1),
        Part::Failed(Why::Broken)
    );
}

#[test]
fn the_log_has_no_word() {
    let mut service = Questions::default();
    let now = Instant::now();
    start(&mut service, 1, 1, now);
    assert!(service.request(1, &next(2), false, now).is_empty());
    let why = Why::Elsewhere("https://private.example/secret".into());
    let end = service.ended(1, Err(why.clone()), now);
    assert!(matches!(
        &end[..],
        [Act::Log("webd: failed"), Act::Reply { .. }]
    ));
    assert_eq!(part(&end, 1, 2), Part::Failed(why));
}

#[test]
fn the_loop_expires_pending_and_unclaimed_answers() {
    let mut service = Questions::default();
    let now = Instant::now();
    let work = start(&mut service, 1, 1, now);
    start(&mut service, 2, 1, now);
    service.ended(2, Ok(("abandoned response".into(), false)), now);
    assert!(service.request(1, &next(2), false, now).is_empty());
    assert_eq!(service.next_wake(), Some(work.until));
    assert!(
        service
            .tick(work.until - Duration::from_millis(1))
            .is_empty()
    );
    let acts = service.tick(work.until);
    assert!(work.cancel.stopped());
    assert_eq!(part(&acts, 1, 2), Part::Failed(Why::Silent));
    assert_eq!(service.next_wake(), None);
    assert_eq!(
        part(&service.request(2, &next(3), false, work.until), 2, 3),
        Part::Failed(Why::Silent)
    );
    assert!(
        service
            .ended(1, Ok(("too late".into(), false)), work.until)
            .is_empty()
    );
}
