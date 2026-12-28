//! [`Fs::replace`]: a file's whole contents, if it still has the version that the caller read.
//! `sumi-kurafs-serve`'s `tests/replace.rs` holds the same cases for `/home`.

use sumi_proto::dir::Access;
use sumi_proto::dir::publish::{CHUNK, LIMIT, Part, Prior};
use sumi_proto::file::transfer::{Target, Transfers};
use sumi_proto::file::{Replace, ReplaceReply};
use sumi_proto::{BUSY, Header, OK, file};
use sumi_proto::{HEADER_LEN, header::set_txid};

use super::*;

const SERVICE: u64 = 77;
/// A later time than the files' own.
const LATER: u64 = NOW + 1;

/// A tree with room, as `ramfsd` runs it.
fn roomy() -> (Fs, Ino) {
    let World { mut fs, tmp, .. } = world(Limits::of_cap(CAP_FRAMES));
    fs.serve_as(SERVICE);
    (fs, tmp)
}

/// The version of `ino` as a client knows it: a `Stat` and the bytes it read.
fn version<'a>(fs: &Fs, ino: Ino, bytes: &'a [u8]) -> Prior<'a> {
    let s = fs.stat(ino).unwrap();
    assert_eq!(s.size, bytes.len() as u64);
    Prior {
        service: s.service_id,
        file: s.file_id,
        mtime_ns: s.mtime_ns,
        bytes,
    }
}

/// Everything that a refusal must leave alone.
fn state(fs: &Fs, ino: Ino) -> (Stat, Vec<u8>, Usage) {
    let s = fs.stat(ino).unwrap();
    (s, read_all(fs, ino), fs.usage(s.uid))
}

#[test]
fn replace_swaps_the_contents_and_keeps_the_file() {
    let (mut fs, tmp) = roomy();
    let sizes = [0, 1, 5, PAGE - 1, PAGE, PAGE + 1, LIMIT];
    for old in sizes {
        for new in sizes {
            let (old, new) = (vec![7; old], vec![8; new]);
            let f = put(&mut fs, tmp, "f", &test(), &old).unwrap();
            fs.set_mode(tmp, "f", 0o640, &test(), NOW).unwrap();
            let before = fs.stat(f).unwrap();
            let q = Replace {
                prior: version(&fs, f, &old),
                bytes: &new,
            };
            assert_eq!(
                fs.replace(f, q, LATER),
                Ok(ReplaceReply { mtime_ns: LATER })
            );
            assert_eq!(read_all(&fs, f), new);
            let after = Stat {
                size: new.len() as u64,
                mtime_ns: LATER,
                ..before
            };
            assert_eq!(fs.stat(f), Ok(after));
            assert_eq!(fs.lookup(tmp, "f", &test()), Ok(f));
            // The pages it holds are the new contents' alone, and are counted so.
            assert_eq!(fs.usage(1000).pages, new.len().div_ceil(PAGE) as u64);
            assert_eq!(fs.recount().1, fs.total());
            // The next save needs no `Stat`: the answer and the bytes sent are the version.
            let q = Replace {
                prior: Prior {
                    mtime_ns: LATER,
                    bytes: &new,
                    ..q.prior
                },
                bytes: b"again",
            };
            assert_eq!(
                fs.replace(f, q, LATER + 1),
                Ok(ReplaceReply {
                    mtime_ns: LATER + 1
                })
            );
            assert_eq!(read_all(&fs, f), b"again");
            // What the last page held past the end is gone: growing shows zeros.
            fs.set_size(f, 8, NOW).unwrap();
            assert_eq!(read_all(&fs, f), b"again\0\0\0");
            fs.unlink(tmp, "f", &test(), NOW).unwrap();
        }
    }
}

/// A service without a number of its own names no file, so 0 is no version of anything.
#[test]
fn replace_needs_a_service_with_a_number() {
    let World { mut fs, tmp, .. } = world(SMALL);
    let f = put(&mut fs, tmp, "f", &test(), b"hello").unwrap();
    let q = Replace {
        prior: version(&fs, f, b"hello"),
        bytes: b"mine",
    };
    assert_eq!(q.prior.service, 0);
    assert_eq!(fs.replace(f, q, LATER), Err(BUSY));
    assert_eq!(read_all(&fs, f), b"hello");
}

/// A file with holes reads as zeros, and so it is compared.
#[test]
fn replace_compares_what_a_read_shows() {
    let (mut fs, tmp) = roomy();
    let f = put(&mut fs, tmp, "f", &test(), b"").unwrap();
    fs.write(f, 2 * PAGE as u64, b"end", NOW).unwrap();
    let mut old = vec![0; 2 * PAGE];
    old.extend(b"end");
    for at in [0, PAGE - 1, PAGE, 2 * PAGE, old.len() - 1] {
        let mut other = old.clone();
        other[at] ^= 1;
        let q = Replace {
            prior: version(&fs, f, &other),
            bytes: b"new",
        };
        assert_eq!(fs.replace(f, q, LATER), Err(BUSY), "{at}");
    }
    let q = Replace {
        prior: version(&fs, f, &old),
        bytes: b"new",
    };
    assert!(fs.replace(f, q, LATER).is_ok());
    assert_eq!(read_all(&fs, f), b"new");
}

#[test]
fn replace_checks_both_sizes_before_storage_changes() {
    let (mut fs, tmp) = roomy();
    let large = vec![42; LIMIT + 1];
    for (old, new) in [(b"".as_slice(), &large[..]), (&large[..], b"".as_slice())] {
        let f = put(&mut fs, tmp, "f", &test(), old).unwrap();
        let before = state(&fs, f);
        let q = Replace {
            prior: version(&fs, f, old),
            bytes: new,
        };
        assert_eq!(fs.replace(f, q, LATER), Err(sumi_proto::BAD_MESSAGE));
        assert_eq!(state(&fs, f), before);
        fs.unlink(tmp, "f", &test(), NOW).unwrap();
    }
}

#[test]
fn replace_refuses_another_version_and_changes_nothing() {
    let (mut fs, tmp) = roomy();
    let f = put(&mut fs, tmp, "f", &test(), b"hello").unwrap();
    let read = version(&fs, f, b"hello");
    let refused = |fs: &mut Fs, prior: Prior<'_>, what: &str| {
        let before = state(fs, f);
        let q = Replace {
            prior,
            bytes: b"mine",
        };
        assert_eq!(fs.replace(f, q, LATER), Err(BUSY), "{what}");
        assert_eq!(state(fs, f), before, "{what}");
    };
    // Another version than the file's.
    refused(
        &mut fs,
        Prior {
            service: 78,
            ..read
        },
        "service",
    );
    refused(&mut fs, Prior { file: tmp, ..read }, "file");
    refused(
        &mut fs,
        Prior {
            mtime_ns: 1,
            ..read
        },
        "time",
    );
    refused(
        &mut fs,
        Prior {
            bytes: b"hellp",
            ..read
        },
        "bytes",
    );
    refused(
        &mut fs,
        Prior {
            bytes: b"hell",
            ..read
        },
        "a shorter size",
    );
    refused(&mut fs, Prior { bytes: b"", ..read }, "no bytes");
    let more = [b"hello".as_slice(), &[0; PAGE]].concat();
    refused(
        &mut fs,
        Prior {
            bytes: &more,
            ..read
        },
        "a longer size",
    );
    // Another program changed the file. The first change keeps its size and time.
    fs.write(f, 0, b"other", NOW).unwrap();
    assert_eq!(version(&fs, f, b"other").mtime_ns, read.mtime_ns);
    refused(&mut fs, read, "other bytes at the same time");
    fs.write(f, 0, b"hello", LATER).unwrap();
    refused(&mut fs, read, "the same bytes at another time");
    fs.set_size(f, LIMIT as u64 + 1, NOW).unwrap();
    refused(&mut fs, read, "larger than any request");
}

#[test]
fn replace_never_brings_a_deleted_file_back() {
    let (mut fs, tmp) = roomy();
    let f = put(&mut fs, tmp, "f", &test(), b"hello").unwrap();
    let g = put(&mut fs, tmp, "g", &test(), b"hello").unwrap();
    let q = Replace {
        prior: version(&fs, f, b"hello"),
        bytes: b"mine",
    };
    // Another file with the same bytes and time takes its name.
    fs.rename(tmp, "g", "f", &test(), NOW).unwrap();
    let before = state(&fs, g);
    assert_eq!(fs.replace(f, q, LATER), Err(NOT_FOUND));
    assert_eq!(fs.lookup(tmp, "f", &test()), Ok(g));
    assert_eq!(state(&fs, g), before);
    let q = Replace {
        prior: version(&fs, g, b"hello"),
        ..q
    };
    fs.unlink(tmp, "f", &test(), NOW).unwrap();
    assert_eq!(fs.replace(g, q, LATER), Err(NOT_FOUND));
    let new = put(&mut fs, tmp, "f", &test(), b"hello").unwrap();
    assert_eq!(fs.replace(g, q, LATER), Err(NOT_FOUND));
    assert_eq!(read_all(&fs, new), b"hello");
    assert_eq!(fs.recount().1, fs.total());
}

#[test]
fn replace_follows_a_renamed_file() {
    let (mut fs, tmp) = roomy();
    let f = put(&mut fs, tmp, "f", &test(), b"hello").unwrap();
    let q = Replace {
        prior: version(&fs, f, b"hello"),
        bytes: b"mine",
    };
    fs.mkdir(tmp, "d", 0o755, &test(), NOW).unwrap();
    fs.rename(tmp, "f", "d/new", &test(), LATER).unwrap();
    // Another file has the old name by now.
    let other = put(&mut fs, tmp, "f", &test(), b"hello").unwrap();
    assert!(fs.replace(f, q, LATER).is_ok());
    let renamed = fs.lookup(tmp, "d/new", &test()).unwrap();
    assert_eq!(read_all(&fs, renamed), b"mine");
    assert_eq!(read_all(&fs, other), b"hello");
}

#[test]
fn replace_refuses_a_folder() {
    let (mut fs, tmp) = roomy();
    let q = Replace {
        prior: version(&fs, tmp, b""),
        bytes: b"mine",
    };
    assert_eq!(fs.replace(tmp, q, LATER), Err(INVALID));
}

/// The owner's limit counts what the file will hold, not both versions: at the limit a file can
/// be saved at its size or smaller, and one page more is refused with nothing changed.
#[test]
fn replace_without_room_keeps_the_old_contents() {
    let World { mut fs, tmp, .. } = world(SMALL);
    fs.serve_as(SERVICE);
    let old = vec![7; 2 * PAGE];
    let f = put(&mut fs, tmp, "f", &guest(), &old).unwrap();
    let rest = put(&mut fs, tmp, "rest", &guest(), b"").unwrap();
    for i in 0..pages_left(&fs, &SMALL, 1001) {
        fs.write(rest, i * PAGE as u64, &[1], NOW).unwrap();
    }
    assert_eq!(pages_left(&fs, &SMALL, 1001), 0);
    let before = state(&fs, f);
    // The limit is its owner's (`replace` is not told who asks).
    let larger = vec![8; 2 * PAGE + 1];
    let q = Replace {
        prior: version(&fs, f, &old),
        bytes: &larger,
    };
    assert_eq!(fs.replace(f, q, LATER), Err(NO_SPACE));
    assert_eq!(state(&fs, f), before);
    let same = vec![9; 2 * PAGE];
    let q = Replace { bytes: &same, ..q };
    assert!(fs.replace(f, q, LATER).is_ok());
    assert_eq!(read_all(&fs, f), same);
    let q = Replace {
        prior: version(&fs, f, &same),
        bytes: b"",
    };
    assert!(fs.replace(f, q, LATER).is_ok());
    assert_eq!(pages_left(&fs, &SMALL, 1001), 2);
    assert_eq!(fs.recount().1, fs.total());
}

/// `CONFINE` to `Replace`, asked as `ramfsd` asks it: `OK` only for a file opened to read and to
/// write. A refusal leaves the level as it was, and `ReadOnly` can still be asked for.
#[test]
fn replace_is_refused_where_nothing_can_be_saved() {
    let confine = |a: &mut Access, to: Access, saves| {
        let mut b = to.request().unwrap();
        set_txid(&mut b, 4).unwrap();
        a.intercept(Header::decode(&b).unwrap(), &b, 0, saves)
    };
    let (mut fs, tmp) = roomy();
    for (name, mode) in [("both", 0o600), ("no-read", 0o200)] {
        put(&mut fs, tmp, name, &test(), b"text").unwrap();
        fs.set_mode(tmp, name, mode, &test(), NOW).unwrap();
    }
    fs.mkdir(tmp, "folder", 0o700, &test(), NOW).unwrap();
    for (path, flags, saves) in [
        ("both", WRITE, true),
        ("both", 0, false),
        ("no-read", WRITE, false),
        ("folder", 0, false),
    ] {
        let o = fs.open(tmp, path, flags, 0, &test(), NOW).unwrap();
        let (answer, level) = match saves {
            true => (OK, Access::Replace),
            false => (DENIED, Access::Normal),
        };
        let mut a = Access::Normal;
        for _ in 0..2 {
            let got = confine(&mut a, Access::Replace, o.read && o.write);
            assert_eq!((got, a), (Some(answer), level), "{path}, {flags}");
        }
        assert_eq!(a.intercept(Header::new(file::READ), &[], 0, saves), None);
        assert_eq!(confine(&mut a, Access::ReadOnly, saves), Some(OK));
    }
}

/// What `ramfsd` keeps for its connections, of about that size, and its unfinished transfers.
type Conns = BTreeMap<u64, [u64; 12]>;

/// `msg`, a part of a `Replace` of `f`, served on the connection `conn` with the allocations of
/// `ramfsd`'s `request`, in their order: the answer, and the reply that the server sends.
fn serve_part(
    fs: &mut Fs,
    (conns, transfers): &mut (Conns, Transfers),
    (conn, f): (u64, Ino),
    msg: &[u8],
) -> (Result<bool, Status>, Vec<u8>) {
    let turn = transfers.begin(conn);
    let c = conns.remove(&conn).unwrap();
    let target = Target::File { allowed: true };
    let r = heap_room()
        .and_then(|()| transfers.part(turn, target, Access::Normal, msg, 0, 1))
        .and_then(|whole| match whole {
            Some(whole) => {
                let q = Replace::decode(&whole)?;
                fs.replace(f, q, LATER).map(|_| true)
            }
            None => Ok(false),
        });
    let reply = vec![0u8; HEADER_LEN + 8];
    conns.insert(conn, c);
    (r, reply)
}

/// Fail the receive buffer, spare space, page allocation and final index probe
/// separately. Even failure on the last page must leave the entire old file.
#[test]
fn replace_on_a_full_heap_never_publishes_a_prefix() {
    let (mut fs, tmp) = roomy();
    let old = vec![7; LIMIT];
    let new = vec![8; LIMIT];
    let f = put(&mut fs, tmp, "f", &test(), &old).unwrap();
    let before = state(&fs, f);
    let q = Replace {
        prior: version(&fs, f, &old),
        bytes: &new,
    };
    let mut whole = vec![0; MAX_REQUEST];
    let n = q.encode(&mut whole).unwrap();
    let mut msgs = Vec::new();
    for (i, data) in whole[..n].chunks(CHUNK).enumerate() {
        let part = Part {
            token: 1,
            offset: (i * CHUNK) as u32,
            total: n as u32,
            data,
        };
        let mut msg = vec![0; sumi_abi::MSG_MAX_BYTES];
        let len = part.encode(&mut msg).unwrap();
        msg.truncate(len);
        set_txid(&mut msg, 9).unwrap();
        msgs.push(msg);
    }
    let conns = (0..8).map(|i| (i, [0; 12])).collect();
    let mut service = (conns, Transfers::default());
    let last = msgs.len() - 1;
    for (part, size, nth) in [
        (0, n, 1),
        (0, HEAP_PROBE, 2),
        (1, HEAP_PROBE, 1),
        (last, PAGE, 1),
        (last, PAGE, LIMIT / PAGE),
        (last, HEAP_PROBE, 2), // Fs::room before allocating the new pages.
        (last, HEAP_PROBE, 3), // Space for the index after allocating every page.
    ] {
        for msg in &msgs[..part] {
            assert_eq!(serve_part(&mut fs, &mut service, (3, f), msg).0, Ok(false));
        }
        let result = counting::refuse(size, nth, || {
            serve_part(&mut fs, &mut service, (3, f), &msgs[part]).0
        });
        assert_eq!(result, Err(NO_SPACE));
        assert_eq!(state(&fs, f), before);
    }
    for (i, msg) in msgs.iter().enumerate() {
        let answer = serve_part(&mut fs, &mut service, (3, f), msg).0;
        assert_eq!(answer, Ok(i == last));
    }
    assert_eq!(read_all(&fs, f), new);
    assert_eq!(fs.recount().1, fs.total());
}
