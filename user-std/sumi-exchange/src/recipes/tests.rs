use super::*;

#[test]
fn each_source_has_exactly_its_own_bounded_arguments() {
    let longest = "a".repeat(64);
    for request in [
        Request::List,
        Request::Read("a-b2"),
        Request::Read(&longest),
        Request::AppList(1, u64::MAX),
        Request::AppRead(u64::MAX, 1, &longest),
    ] {
        let mut bytes = request.encode().unwrap();
        assert!(bytes.len() <= REQUEST_MAX);
        assert!(Request::decode(&bytes) == Some(request));
        for n in 0..bytes.len() {
            assert!(Request::decode(&bytes[..n]).is_none());
        }
        bytes.push(0);
        assert!(Request::decode(&bytes).is_none());
    }
    for bad in [
        "",
        ".",
        "..",
        "a/b",
        "/home/b",
        "b\\a",
        "a\0",
        "é",
        "A",
        "-a",
        "a-",
        "a--b",
        "a_b",
        &"a".repeat(65),
    ] {
        assert!(Request::Read(bad).encode().is_none());
        assert!(Request::AppRead(1, 2, bad).encode().is_none());
        let mut forged = b"SKR1".to_vec();
        forged.push(bad.len() as u8);
        forged.extend_from_slice(bad.as_bytes());
        assert!(Request::decode(&forged).is_none());
        let mut app = b"SAR1".to_vec();
        app.extend_from_slice(&[1; 16]);
        app.extend_from_slice(&forged[4..]);
        assert!(Request::decode(&app).is_none());
    }
    assert!(Request::decode(b"SKR1\x01\xff").is_none());
    assert!(Request::decode(b"SKL2").is_none());
}

#[test]
fn an_app_recipe_needs_a_generation_and_a_window() {
    for (g, w) in [(0_u64, 1_u64), (1, 0), (0, 0)] {
        assert!(Request::AppList(g, w).encode().is_none());
        assert!(Request::AppRead(g, w, "x").encode().is_none());
        let mut forged = b"SAL1".to_vec();
        forged.extend_from_slice(&g.to_le_bytes());
        forged.extend_from_slice(&w.to_le_bytes());
        assert!(Request::decode(&forged).is_none());
        forged[..4].copy_from_slice(b"SAR1");
        forged.extend_from_slice(b"\x01x");
        assert!(Request::decode(&forged).is_none());
    }
}

#[test]
fn a_reply_must_be_whole_and_bounded() {
    let names = (0..MAX).map(|i| format!("{i:064}")).collect();
    for answer in [
        Reply::Names(vec![]),
        Reply::Names(names),
        Reply::File(b"one\n\0\xff".to_vec()),
        Reply::File(vec![9; FILE_MAX]),
    ] {
        let mut bytes = answer.encode().unwrap();
        assert!(bytes.len() <= REPLY_MAX);
        assert!(Reply::decode(&bytes) == Some(answer));
        for n in 0..bytes.len() {
            assert!(Reply::decode(&bytes[..n]).is_none());
        }
        bytes.push(0);
        assert!(Reply::decode(&bytes).is_none());
    }
    assert!(Reply::File(vec![1; FILE_MAX + 1]).encode().is_none());
    let mut long = Reply::File(vec![1; FILE_MAX]).encode().unwrap();
    long.push(1);
    long[4..6].copy_from_slice(&((FILE_MAX + 1) as u16).to_le_bytes());
    assert!(Reply::decode(&long).is_none());
}

#[test]
fn a_list_cannot_repeat_or_hide_a_bad_name() {
    for names in [
        vec!["a", "a"],
        vec!["a", "b", "a"],
        vec!["b", "a"],
        vec!["a", ".."],
    ] {
        assert!(
            Reply::Names(names.into_iter().map(String::from).collect())
                .encode()
                .is_none()
        );
    }
    let names = (0..=MAX).map(|i| format!("n{i:02}")).collect();
    assert!(Reply::Names(names).encode().is_none());
    for bad in [
        b"SKN1\x02\x01a\x01a".as_slice(),
        b"SKN1\x02\x01b\x01a",
        b"SKN1\x01\x02..",
        b"SKN1\x01\x01\xff",
        b"SKN1\x01\x00",
        b"SKN1\x00\x01a",
    ] {
        assert!(Reply::decode(bad).is_none());
    }
    let mut long = b"SKN1".to_vec();
    long.push((MAX + 1) as u8);
    for i in 0..=MAX {
        put_name(&mut long, &format!("n{i:02}")).unwrap();
    }
    assert!(Reply::decode(&long).is_none());
}
