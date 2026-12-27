use super::*;

#[test]
fn the_rows_travel_separately() {
    assert_eq!(START, *b"SW01");
    let job = Job {
        line: "head -n 2".into(),
        bytes: ROWS_MAX,
    };
    let encoded = job.encode().unwrap();
    assert_eq!(encoded.len(), 8 + job.line.len());
    assert!(Job::decode(&encoded, 1) == Some(job));
    for n in [0, 2] {
        assert!(Job::decode(&encoded, n).is_none());
    }
    for n in 0..=8 {
        assert!(Job::decode(&encoded[..n], 1).is_none());
    }
    let mut invalid = encoded;
    invalid[8] = 0xff;
    assert!(Job::decode(&invalid, 1).is_none());
}

#[test]
fn replies_require_exactly_the_expected_handles() {
    for said in [
        Said::Out {
            bytes: 0,
            cut: false,
        },
        Said::Out {
            bytes: ROWS_MAX,
            cut: true,
        },
        Said::Wrong {
            program: 8,
            status: 127,
            said: "á".repeat(512),
        },
        Said::Refused("No such program".into()),
    ] {
        let n = usize::from(matches!(said, Said::Out { .. }));
        let encoded = said.encode().unwrap();
        assert!(Said::decode(&encoded, n) == Some(said));
        assert!(Said::decode(&encoded, 1 - n).is_none());
        assert!(Said::decode(&encoded, 2).is_none());
    }
}

#[test]
fn no_malformed_sizes_status_or_strings() {
    for bytes in [0, ROWS_MAX + 1, u64::MAX] {
        assert!(
            Job {
                line: "head".into(),
                bytes
            }
            .encode()
            .is_none()
        );
    }
    for line in [String::new(), "a".repeat(4097)] {
        assert!(Job { line, bytes: 1 }.encode().is_none());
    }
    for said in [
        Said::Out {
            bytes: ROWS_MAX + 1,
            cut: false,
        },
        Said::Wrong {
            program: 0,
            status: 1,
            said: String::new(),
        },
        Said::Wrong {
            program: 1,
            status: 0,
            said: String::new(),
        },
        Said::Wrong {
            program: 9,
            status: 1,
            said: String::new(),
        },
        Said::Refused("a".repeat(1025)),
    ] {
        assert!(said.encode().is_none());
    }
    let mut out = Said::Out {
        bytes: 1,
        cut: false,
    }
    .encode()
    .unwrap();
    for n in 0..out.len() {
        assert!(Said::decode(&out[..n], 1).is_none());
    }
    out.push(0);
    assert!(Said::decode(&out, 1).is_none());
    assert!(Said::decode(&[2, 0xff], 0).is_none());
    out.pop();
    out[1] = 2;
    assert!(Said::decode(&out, 1).is_none());
}

#[test]
fn random_bytes_never_panic() {
    let mut seed = 12_u32;
    for len in 0..=MAX + 2 {
        let mut bytes = vec![0; len];
        for b in &mut bytes {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            *b = (seed >> 24) as u8;
        }
        let count = len % 3;
        if let Some(job) = Job::decode(&bytes, count) {
            assert_eq!(job.encode().unwrap(), bytes);
        }
        if let Some(said) = Said::decode(&bytes, count) {
            assert_eq!(said.encode().unwrap(), bytes);
        }
    }
}
