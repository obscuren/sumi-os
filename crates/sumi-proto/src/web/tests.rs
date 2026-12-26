use super::*;
use crate::{HEADER_LEN, Header, header};
use std::{format, vec, vec::Vec};

fn raw(ordinal: u32, body: &[u8]) -> Vec<u8> {
    let mut buf = vec![0; HEADER_LEN];
    Header::new(ordinal).encode(&mut buf).unwrap();
    buf.extend_from_slice(body);
    buf
}

fn check<T: for<'a> Body<'a> + PartialEq + core::fmt::Debug>(message: T, bytes: &[u8]) {
    let mut buf = vec![0; bytes.len()];
    assert_eq!(header::encode(&message, &mut buf), Ok(bytes.len()));
    assert_eq!(buf, bytes);
    assert_eq!(header::decode(&buf).as_ref(), Ok(&message));
    header::set_txid(&mut buf, 15).unwrap();
    assert_eq!(header::decode(&buf).as_ref(), Ok(&message));
    for len in 0..bytes.len() {
        assert_eq!(header::decode::<T>(&bytes[..len]), Err(BAD_MESSAGE));
        buf[len] = 0xaa;
        assert!(header::encode(&message, &mut buf[..len]).is_err());
        assert_eq!(buf[len], 0xaa);
    }
    for pos in [4, 8, 12] {
        let mut bad = bytes.to_vec();
        bad[pos] ^= 1;
        assert_eq!(header::decode::<T>(&bad), Err(BAD_MESSAGE));
    }
    let mut longer = bytes.to_vec();
    longer.push(0);
    assert_eq!(header::decode::<T>(&longer), Err(BAD_MESSAGE));
}

#[test]
fn the_numbers_are_pinned() {
    assert_eq!(PATH, "/svc/web");
    assert_eq!([ASK, NEXT], [0x1b00, 0x1b01]);
    assert_eq!([WORDS_MAX, ADDRESS_MAX], [256, 2048]);
    assert_eq!([TEXT_MAX, ANSWER_MAX], [32768, 262144]);
    assert_eq!([ASK_MAX, REPLY_MAX], [2067, 32787]);
}

#[test]
fn asks_and_parts_round_trip() {
    check(
        Ask::Page {
            address: "https://e.test/".into(),
        },
        &raw(ASK, b"\x02\x0f\0https://e.test/"),
    );
    check(
        Ask::Lookup {
            words: "a b".into(),
        },
        &raw(ASK, b"\x03\x03\0a b"),
    );
    check(Next, &raw(NEXT, &[]));
    check(
        Part::Text("first\n".into()),
        &raw(NEXT, b"\x01\x06\0first\n"),
    );
    for cut in [false, true] {
        check(Part::End { cut }, &raw(NEXT, &[2, u8::from(cut)]));
    }
    for (why, body) in [
        (Why::Offline, &[3, 1][..]),
        (Why::NoSuchHost, &[3, 2]),
        (Why::Inside, &[3, 3]),
        (Why::Address, &[3, 4]),
        (
            Why::Elsewhere("https://e.test/".into()),
            b"\x03\x05\x0f\0https://e.test/",
        ),
        (
            Why::Certificate("bad date".into()),
            b"\x03\x06\x08\0bad date",
        ),
        (Why::NoDate, &[3, 7]),
        (Why::Status(404), &[3, 8, 0x94, 1]),
        (Why::NotText("image/png".into()), b"\x03\x09\x09\0image/png"),
        (Why::Charset("UTF-32".into()), b"\x03\x0a\x06\0UTF-32"),
        (Why::Silent, &[3, 11]),
        (Why::Broken, &[3, 12]),
        (Why::Changed, &[3, 14]),
    ] {
        check(Part::Failed(why), &raw(NEXT, body));
    }
}

fn text_bytes(ordinal: u32, tags: &[u8], text: &str) -> Vec<u8> {
    let mut buf = raw(ordinal, tags);
    buf.extend_from_slice(&u16::try_from(text.len()).unwrap().to_le_bytes());
    buf.extend_from_slice(text.as_bytes());
    buf
}

fn bad<T: for<'a> Body<'a> + PartialEq + core::fmt::Debug>(value: T, bytes: &[u8]) {
    assert_eq!(
        header::encode(&value, &mut vec![0; MSG_MAX_BYTES]),
        Err(BAD_MESSAGE)
    );
    assert_eq!(header::decode::<T>(bytes), Err(BAD_MESSAGE));
}

#[test]
fn only_a_recognisable_https_recipient_can_be_shown() {
    assert_eq!(fetch_host("HTTPS://A.Example:443?q=x"), Some("A.Example"));
    assert_eq!(
        fetch_host("https://a.example/?u=@b.example"),
        Some("a.example")
    );
    for bad in [
        "http://a.example/",
        "https://alice@a.example/",
        "https://a.example:8080/",
        "https://a.example/#anchor",
        "https://a.example\\@b.example/",
        "https://10.2.3.4",
        "https://a.example:443:443",
        "https://a..example",
        "https://a.example./",
        "https://one",
        "https://a.example/with spaces",
        "https://a.example/%20\n",
    ] {
        assert_eq!(fetch_host(bad), None, "{bad}");
    }
}

#[test]
fn an_address_with_a_space_is_refused() {
    for text in [
        "https://e.test/a b",
        "a\tb",
        "a\u{7f}",
        "é",
        "",
        &"a".repeat(ADDRESS_MAX + 1),
    ] {
        bad(
            Ask::Page {
                address: text.into(),
            },
            &text_bytes(ASK, &[2], text),
        );
        bad(
            Part::Failed(Why::Elsewhere(text.into())),
            &text_bytes(NEXT, &[3, 5], text),
        );
    }
}

#[test]
fn words_and_failure_details_have_limits() {
    let words = "é".repeat(WORDS_MAX / 2);
    check(
        Ask::Lookup {
            words: words.clone(),
        },
        &text_bytes(ASK, &[3], &words),
    );
    for text in ["", " ", "a\0b", &(words + "x")] {
        bad(
            Ask::Lookup { words: text.into() },
            &text_bytes(ASK, &[3], text),
        );
    }
    for (kind, why, max, invalid) in [
        (6, Why::Certificate as fn(String) -> Why, 1024, "bad\nbad"),
        (9, Why::NotText, 64, "text/HTML"),
        (10, Why::Charset, 64, "utf/16"),
    ] {
        let text = "a".repeat(max);
        check(
            Part::Failed(why(text.clone())),
            &text_bytes(NEXT, &[3, kind], &text),
        );
        for value in ["", " ", invalid, &(text + "a")] {
            bad(
                Part::Failed(why(value.into())),
                &text_bytes(NEXT, &[3, kind], value),
            );
        }
    }
    for status in [99_u16, 1000] {
        let [lo, hi] = status.to_le_bytes();
        bad(
            Part::Failed(Why::Status(status)),
            &raw(NEXT, &[3, 8, lo, hi]),
        );
    }
}

#[test]
fn the_largest_part_fits_a_message() {
    let mut buf = vec![0; MSG_MAX_BYTES];
    let page = Ask::Page {
        address: "a".repeat(ADDRESS_MAX),
    };
    assert_eq!(page.encode(&mut buf), Ok(ASK_MAX));
    assert_eq!(Ask::decode(&buf[..ASK_MAX]), Ok(page));
    let part = Part::Text("a".repeat(TEXT_MAX));
    assert_eq!(part.encode(&mut buf), Ok(REPLY_MAX));
    assert_eq!(Part::decode(&buf[..REPLY_MAX]), Ok(part));
    for text in ["", &"a".repeat(TEXT_MAX + 1)] {
        bad(Part::Text(text.into()), &text_bytes(NEXT, &[1], text));
    }
}

#[test]
fn a_bad_tag_boolean_or_utf8_is_refused() {
    for body in [
        &[0, 1, 0, b'x'][..],
        &[4, 1, 0, b'x'],
        &[2, 1, 0, 255],
        &[3, 1, 0, 255],
    ] {
        assert_eq!(Ask::decode(&raw(ASK, body)), Err(BAD_MESSAGE));
    }
    for body in [&[0][..], &[4], &[2, 2], &[3, 0], &[3, 15], &[1, 1, 0, 255]] {
        assert_eq!(Part::decode(&raw(NEXT, body)), Err(BAD_MESSAGE));
    }
}

#[test]
fn random_bytes_never_panic() {
    let mut seed = 0x68ab_9653_9fc7_bc13_u64;
    let mut byte = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed as u8
    };
    for i in 0..10_000 {
        let mut buf = vec![0; usize::from(byte())];
        buf.fill_with(&mut byte);
        if i % 2 == 0 && buf.len() > HEADER_LEN {
            Header::new(ASK).encode(&mut buf).unwrap();
            buf[HEADER_LEN] = byte() % 5;
        }
        let _ = Ask::decode(&buf);
        if i % 2 == 0 && buf.len() > HEADER_LEN {
            Header::new(NEXT).encode(&mut buf).unwrap();
        }
        let _ = Next::decode(&buf);
        let _ = Part::decode(&buf);
    }
}

#[test]
fn debug_says_no_word() {
    let secret = "sentinel";
    let word = || String::from(secret);
    for ask in [Ask::Lookup { words: word() }, Ask::Page { address: word() }] {
        assert!(!format!("{ask:?}").contains(secret));
    }
    assert!(!format!("{:?}", Part::Text(word())).contains(secret));
    for why in [
        Why::Certificate(word()),
        Why::Elsewhere(word()),
        Why::NotText(word()),
        Why::Charset(word()),
    ] {
        assert!(!format!("{why:?}").contains(secret));
        assert!(!format!("{:#?}", Part::Failed(why)).contains(secret));
    }
}

#[test]
fn the_retired_kinds_are_never_reinterpreted() {
    assert_eq!(Ask::decode(&text_bytes(ASK, &[1], "a")), Err(BAD_MESSAGE));
    assert_eq!(Part::decode(&raw(NEXT, &[3, 13])), Err(BAD_MESSAGE));
}
