//! [`Fs::replace`]: a file's whole contents, if it still has the version that the caller read.
//! `sumi-ramfs`'s `tests/replace.rs` holds the same cases for `/tmp`.

use std::{format, vec};

use sumi_kurafs::Cadence;
use sumi_kurafs::quota::Limits;
use sumi_kurafs::sim::Rng;
use sumi_proto::dir::publish::{LIMIT, Prior, Publish};
use sumi_proto::dir::watch as w;
use sumi_proto::file::{Replace, ReplaceReply};
use sumi_proto::{BUSY, IO, NO_SPACE, NOT_FOUND};

use super::history::point;
use super::policy::{exhaust, flaky_world, put_mib, small_world};
use super::tree::sealed_world;
use super::watch::{next, register};
use super::*;
use crate::{Ask, Mono, Stat};

/// A later time than the files' own.
const LATER: u64 = NOW + 1;
const PAGE: usize = 4096;

/// The version of `node` as a client knows it: a `Stat` and the bytes it read.
fn version<'a, D: sumi_kurafs::Disk>(fs: &mut Fs<D>, node: Node, bytes: &'a [u8]) -> Prior<'a> {
    let s = fs.stat(node).unwrap();
    assert_eq!(s.size, bytes.len() as u64);
    Prior {
        service: s.service_id,
        file: s.file_id,
        mtime_ns: s.mtime_ns,
        bytes,
    }
}

/// Everything that a refusal must leave alone.
fn state(fs: &mut Fs<SimDisk>, node: Node) -> (Stat, Vec<u8>) {
    (fs.stat(node).unwrap(), read_all(fs, node))
}

/// As in `heap_room_for`, the ordinary spare must still fit beside the workspace.
fn constrained(free: usize) -> impl FnOnce(usize) -> Result<(), Status> {
    move |bytes| {
        if bytes.saturating_add(sumi_ramfs::HEAP_PROBE) > free {
            Err(NO_SPACE)
        } else {
            Ok(())
        }
    }
}

#[test]
fn replace_and_publish_need_the_prior_buffer_and_a_whole_extent() {
    let World { mut fs, tmp, .. } = world();
    // Cutting a committed BIG extent keeps all its pages. A compare of the remaining
    // 96 KiB reads the whole 128 KiB from the store even when saving an empty file.
    let extent = usize::from(sumi_kurafs::BIG) * PAGE;
    let f = put(&mut fs, tmp, "f", &test(), &vec![7; extent]).unwrap();
    fs.commit(NOW).unwrap();
    fs.set_size(f, LIMIT as u64, NOW).unwrap();
    fs.commit(NOW).unwrap();
    let old = vec![7; LIMIT];
    let prior = version(&mut fs, f, &old);
    let q = Replace { prior, bytes: b"" };
    let p = Publish {
        name: "f",
        prior: Some(prior),
        bytes: b"",
    };
    let before = state(&mut fs, f);
    let commit = fs.pool().last_commit();
    for free in [160 << 10, sumi_ramfs::HEAP_PROBE + LIMIT + extent - 1] {
        assert_eq!(
            fs.replace_and_sync(f, q, LATER, constrained(free)),
            Err(NO_SPACE)
        );
        assert_eq!(
            fs.publish_and_sync(tmp, p, "stage", &test(), LATER, constrained(free)),
            Err(NO_SPACE)
        );
        assert_eq!(fs.pool().last_commit(), commit);
        assert_eq!(state(&mut fs, f), before);
        assert_eq!(fs.lookup(tmp, "stage", &test()), Err(NOT_FOUND));
    }
    fs.replace_and_sync(f, q, LATER, sumi_ramfs::heap_room_for)
        .unwrap();
    assert!(read_all(&mut fs, f).is_empty());
}

#[test]
fn replace_quota_probe_counts_clean_nodes_even_with_no_dirty_pages() {
    let World { mut fs, tmp, .. } = world();
    let v = fs.pool_mut().volume("tmp-test").unwrap().unwrap();
    // The fixture has eight volumes, two chunks and one pending extent.
    // Include the change and two name operations, one block for old
    // extents and one per 15 new pages, even without snapshots.
    let node = 5 * PAGE;
    // The next commit holds 64 metadata blocks and one bitmap rewrite.
    let paths = 64 + 1 + 3 * sumi_kurafs::RESERVE_PER_OP as usize;
    let shared = 8 * 32 + 2 * (128 + 32) + 256 + paths * node;
    assert_eq!(
        fs.pool().save_projection_bytes(v, 1, 1),
        Ok(shared + 2 * node)
    );
    assert_eq!(
        fs.pool().save_projection_bytes(v, LIMIT, LIMIT),
        Ok(shared + 3 * node)
    );
    let mut files = Vec::new();
    for i in 0..24 {
        files.push(put(&mut fs, tmp, &format!("note{i}"), &test(), &[7; 1024]).unwrap());
    }
    let limits = Limits {
        limit: 1 << 20,
        ..Default::default()
    };
    fs.pool_mut().set_limits(v, limits, NOW).unwrap();
    let mut fs = reopen(fs);
    let cold = fs.pool().save_projection_bytes(v, 1, 1).unwrap();
    for f in files {
        fs.stat(f).unwrap();
    }
    assert_eq!(fs.pool().dirty_blocks(), 0);
    assert!(fs.pool().save_projection_bytes(v, 1, 1).unwrap() > cold);
}

#[test]
fn replace_and_publish_count_each_removed_volume_in_the_quota_trial() {
    let mut first = None;
    for count in [2, 4, 32] {
        let World { mut fs, tmp, .. } = world();
        let f = put(&mut fs, tmp, "f", &test(), b"x").unwrap();
        let target = fs.pool_mut().volume("tmp-test").unwrap().unwrap();
        let limits = Limits {
            limit: 1 << 20,
            ..Default::default()
        };
        fs.pool_mut().set_limits(target, limits, NOW).unwrap();
        let mut removed = Vec::new();
        for i in 0..count {
            let name = format!("old{i}");
            removed.push(
                fs.pool_mut()
                    .create_volume(
                        &name,
                        test_uuid().unwrap(),
                        VolumeKind::File,
                        owner(0, 0, 0o700),
                        NOW,
                    )
                    .unwrap(),
            );
        }
        fs.commit(NOW).unwrap();
        for v in removed {
            fs.pool_mut().remove_volume(v).unwrap();
        }
        // All the removals enter one commit. No walk has run yet.
        let mut fs = reopen(fs);
        let prior = version(&mut fs, f, b"x");
        let before = state(&mut fs, f);
        let commit = fs.pool().last_commit();
        let room = fs.pool().save_projection_bytes(target, 1, 1).unwrap()
            + sumi_ramfs::HEAP_PROBE
            + usize::from(sumi_kurafs::BIG) * PAGE
            + 2;
        // Even the root pointer alone costs 96 bytes per additional row.
        let minimum = *first.get_or_insert(room) + (count - 2) * 96;
        assert!(
            room >= minimum,
            "{count} removals, {room} bytes, need {minimum}"
        );
        let q = Replace { prior, bytes: b"y" };
        let p = Publish {
            name: "f",
            prior: Some(prior),
            bytes: b"y",
        };
        assert_eq!(
            fs.replace_and_sync(f, q, LATER, constrained(minimum - 1)),
            Err(NO_SPACE)
        );
        assert_eq!(
            fs.publish_and_sync(tmp, p, "stage", &test(), LATER, constrained(minimum - 1)),
            Err(NO_SPACE)
        );
        assert_eq!(fs.pool().last_commit(), commit);
        assert_eq!(state(&mut fs, f), before);
        assert_eq!(fs.lookup(tmp, "stage", &test()), Err(NOT_FOUND));
        fs.replace_and_sync(f, q, LATER, sumi_ramfs::heap_room_for)
            .unwrap();
        assert_eq!(read_all(&mut fs, f), b"y");
    }
}

#[test]
fn replace_and_publish_count_the_snapshots_of_another_reserved_volume() {
    let World { mut fs, tmp, .. } = world();
    let f = put(&mut fs, tmp, "f", &test(), b"x").unwrap();
    fs.commit(NOW).unwrap();
    let target = fs.pool_mut().volume("tmp-test").unwrap().unwrap();
    let home = fs.pool_mut().volume("home/test").unwrap().unwrap();
    let prior = version(&mut fs, f, b"x");
    let q = Replace { prior, bytes: b"y" };
    let p = Publish {
        name: "f",
        prior: Some(prior),
        bytes: b"y",
    };
    // Neither volume has a limit. The commit nevertheless remeasures the
    // reserve in home/test, with a unique-byte count and cut indexes.
    for n in 40..72 {
        point(&mut fs, n);
    }
    // Measure the same catalogue without and with a guarantee. Age out
    // pending releases on both sides so they cannot mask a missing index.
    let mut now = NOW;
    let mut clean = |fs: &mut Fs<SimDisk>| {
        for _ in 0..70 {
            now += 301_000_000_000;
            fs.commit(now).unwrap();
        }
        assert_eq!(fs.pool().usage().pending_blocks, 0);
        fs.pool().save_projection_bytes(target, 1, 1).unwrap()
    };
    let base = clean(&mut fs);
    let limits = Limits {
        reserve: 1 << 20,
        ..Default::default()
    };
    fs.pool_mut().set_limits(home, limits, NOW).unwrap();
    let reserved = clean(&mut fs);
    assert!(reserved >= base + 256 + 32 * 32);
    assert_eq!(fs.pool().limits(target).unwrap().limit, 0);
    assert_eq!(fs.pool().snapshots(home).unwrap().len(), 32);
    let before = state(&mut fs, f);
    let commit = fs.pool().last_commit();
    // Cover the ordinary probe, the other commit costs and the guarantee.
    // The two cut maps still need at least 32 bytes per snapshot.
    let ordinary = sumi_ramfs::HEAP_PROBE + usize::from(sumi_kurafs::BIG) * PAGE + 2;
    let free = ordinary + base + 256 + 32 * 32 - 1;
    assert_eq!(
        fs.replace_and_sync(f, q, LATER, constrained(free)),
        Err(NO_SPACE)
    );
    assert_eq!(
        fs.publish_and_sync(tmp, p, "stage", &test(), LATER, constrained(free)),
        Err(NO_SPACE)
    );
    assert_eq!(fs.pool().last_commit(), commit);
    assert_eq!(state(&mut fs, f), before);
    assert_eq!(fs.lookup(tmp, "stage", &test()), Err(NOT_FOUND));
    fs.replace_and_sync(f, q, LATER, sumi_ramfs::heap_room_for)
        .unwrap();
    assert_eq!(read_all(&mut fs, f), b"y");
}

#[test]
fn replace_and_publish_need_room_for_unrelated_dirty_data_in_a_quota_trial() {
    let World { mut fs, tmp, home } = world();
    let f = put(&mut fs, tmp, "f", &test(), b"x").unwrap();
    let sibling = put(&mut fs, home, "guest/g", &guest(), b"").unwrap();
    fs.commit(NOW).unwrap();
    let v = fs.pool_mut().volume("tmp-test").unwrap().unwrap();
    let limits = Limits {
        limit: 1 << 20,
        ..Default::default()
    };
    fs.pool_mut().set_limits(v, limits, NOW).unwrap();
    let prior = version(&mut fs, f, b"x");
    let q = Replace { prior, bytes: b"y" };
    let p = Publish {
        name: "f",
        prior: Some(prior),
        bytes: b"y",
    };
    let mut clean = 0;
    let refused = fs.replace_and_sync(f, q, LATER, |extra| {
        clean = extra + sumi_ramfs::HEAP_PROBE;
        Err(NO_SPACE)
    });
    assert_eq!(refused, Err(NO_SPACE));

    let other = vec![9; 256 << 10];
    fs.with_room(NOW, |fs| fs.write(sibling, 0, &other, NOW))
        .unwrap();
    let before = state(&mut fs, f);
    let commit = fs.pool().last_commit();
    let dirty = fs.pool().dirty_blocks();
    assert!(dirty >= (other.len() / PAGE) as u64);
    // The projected pool clones the dirty pages and stores its own materialised writes.
    for free in [160 << 10, clean + 2 * other.len() - 1] {
        assert_eq!(
            fs.replace_and_sync(f, q, LATER, constrained(free)),
            Err(NO_SPACE)
        );
        assert_eq!(
            fs.publish_and_sync(tmp, p, "stage", &test(), LATER, constrained(free)),
            Err(NO_SPACE)
        );
        assert_eq!(fs.pool().last_commit(), commit);
        assert_eq!(fs.pool().dirty_blocks(), dirty);
        assert_eq!(fs.changed_calls(), 1);
        assert!(!fs.pool().is_failed());
        assert_eq!(state(&mut fs, f), before);
        assert_eq!(read_all(&mut fs, sibling), other);
    }
    fs.publish_and_sync(tmp, p, "stage", &test(), LATER, sumi_ramfs::heap_room_for)
        .unwrap();
    let published = fs.lookup(tmp, "f", &test()).unwrap();
    assert_eq!(read_all(&mut fs, published), b"y");
    assert_eq!(read_all(&mut fs, sibling), other);
    assert!(fs.pool().last_commit() > commit);
    assert_eq!(fs.pool().dirty_blocks(), 0);
}

#[test]
fn replace_swaps_the_contents_and_keeps_the_file() {
    let World { mut fs, home, .. } = world();
    let sizes = [0, 1, 5, PAGE - 1, PAGE, PAGE + 1, LIMIT];
    for old in sizes {
        for new in sizes {
            let (old, new) = (vec![7; old], vec![8; new]);
            let f = put(&mut fs, home, "test/f", &test(), &old).unwrap();
            fs.set_mode(home, "test/f", 0o640, &test(), NOW).unwrap();
            let before = fs.stat(f).unwrap();
            let q = Replace {
                prior: version(&mut fs, f, &old),
                bytes: &new,
            };
            assert_eq!(
                fs.replace(f, q, LATER),
                Ok(ReplaceReply { mtime_ns: LATER })
            );
            assert_eq!(read_all(&mut fs, f), new);
            // One step of `data_gen` (K11), and nothing else moved.
            let after = Stat {
                size: new.len() as u64,
                mtime_ns: LATER,
                data_gen: before.data_gen + 1,
                ..before
            };
            assert_eq!(fs.stat(f), Ok(after));
            assert_eq!(fs.lookup(home, "test/f", &test()), Ok(f));
            // The next save needs no `Stat`: the answer and the bytes sent are the version.
            let q = Replace {
                prior: Prior {
                    mtime_ns: LATER,
                    bytes: &new,
                    ..q.prior
                },
                bytes: b"again",
            };
            let mtime_ns = LATER + 1;
            assert_eq!(fs.replace(f, q, mtime_ns), Ok(ReplaceReply { mtime_ns }));
            assert_eq!(read_all(&mut fs, f), b"again");
            fs.unlink(home, "test/f", &test(), NOW).unwrap();
            fs.commit(NOW).unwrap();
        }
    }
    assert!(fs.pool_mut().check().unwrap().is_clean());
}

#[test]
fn replace_checks_both_sizes_before_storage_changes() {
    let World { mut fs, tmp, .. } = world();
    let large = vec![42; LIMIT + 1];
    for (old, new) in [(b"".as_slice(), &large[..]), (&large[..], b"".as_slice())] {
        let f = put(&mut fs, tmp, "f", &test(), old).unwrap();
        let before = state(&mut fs, f);
        let q = Replace {
            prior: version(&mut fs, f, old),
            bytes: new,
        };
        assert_eq!(fs.replace(f, q, LATER), Err(sumi_proto::BAD_MESSAGE));
        assert_eq!(state(&mut fs, f), before);
        fs.unlink(tmp, "f", &test(), NOW).unwrap();
    }
}

#[test]
fn replace_refuses_another_version_and_changes_nothing() {
    let World { mut fs, home, .. } = world();
    let f = put(&mut fs, home, "test/f", &test(), b"hello").unwrap();
    let read = version(&mut fs, f, b"hello");
    let refused = |fs: &mut Fs<SimDisk>, prior: Prior<'_>, what: &str| {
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
    refused(&mut fs, Prior { file: 1, ..read }, "file");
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
    assert_eq!(version(&mut fs, f, b"other").mtime_ns, read.mtime_ns);
    refused(&mut fs, read, "other bytes at the same time");
    fs.write(f, 0, b"hello", LATER).unwrap();
    refused(&mut fs, read, "the same bytes at another time");
    fs.set_size(f, LIMIT as u64 + 1, NOW).unwrap();
    refused(&mut fs, read, "larger than any request");
}

#[test]
fn replace_never_brings_a_deleted_file_back() {
    let World { mut fs, home, .. } = world();
    let f = put(&mut fs, home, "test/f", &test(), b"hello").unwrap();
    let g = put(&mut fs, home, "test/g", &test(), b"hello").unwrap();
    let q = Replace {
        prior: version(&mut fs, f, b"hello"),
        bytes: b"mine",
    };
    // Another file with the same bytes and time takes its name.
    fs.rename(home, "test/g", "test/f", &test(), NOW).unwrap();
    let before = state(&mut fs, g);
    assert_eq!(fs.replace(f, q, LATER), Err(NOT_FOUND));
    assert_eq!(fs.lookup(home, "test/f", &test()), Ok(g));
    assert_eq!(state(&mut fs, g), before);
    let q = Replace {
        prior: version(&mut fs, g, b"hello"),
        ..q
    };
    fs.unlink(home, "test/f", &test(), NOW).unwrap();
    assert_eq!(fs.replace(g, q, LATER), Err(NOT_FOUND));
    // Nor after a commit, a new mount and a new file at the name.
    let mut fs = reopen(fs);
    let new = put(&mut fs, home, "test/f", &test(), b"hello").unwrap();
    assert_ne!(new, g, "a number is not given again");
    assert_eq!(fs.replace(g, q, LATER), Err(NOT_FOUND));
    assert_eq!(read_all(&mut fs, new), b"hello");
}

#[test]
fn replace_follows_a_renamed_file() {
    let World { mut fs, home, .. } = world();
    let f = put(&mut fs, home, "test/f", &test(), b"hello").unwrap();
    let q = Replace {
        prior: version(&mut fs, f, b"hello"),
        bytes: b"mine",
    };
    fs.mkdir(home, "test/d", 0o755, &test(), NOW).unwrap();
    fs.rename(home, "test/f", "test/d/new", &test(), LATER)
        .unwrap();
    // Another file has the old name by now.
    let other = put(&mut fs, home, "test/f", &test(), b"hello").unwrap();
    assert!(fs.replace(f, q, LATER).is_ok());
    let renamed = fs.lookup(home, "test/d/new", &test()).unwrap();
    assert_eq!(read_all(&mut fs, renamed), b"mine");
    assert_eq!(read_all(&mut fs, other), b"hello");
}

/// The volumes of `/home` that are not files, a sealed volume and a saved version: refused
/// before anything is compared, also with the right version.
#[test]
fn replace_refuses_what_cannot_be_written() {
    let (World { mut fs, home, .. }, sys) = sealed_world();
    let tool = fs.lookup(sys, "bin/tool", &root()).unwrap();
    let q = Replace {
        prior: version(&mut fs, tool, b"tool!"),
        bytes: b"mine",
    };
    let before = state(&mut fs, tool);
    assert_eq!(fs.replace(tool, q, LATER), Err(DENIED));
    let wrong = Prior {
        mtime_ns: 1,
        ..q.prior
    };
    assert_eq!(
        fs.replace(tool, Replace { prior: wrong, ..q }, LATER),
        Err(DENIED)
    );
    assert_eq!(state(&mut fs, tool), before);

    let live = put(&mut fs, home, "test/a", &test(), b"old").unwrap();
    let (_, name) = point(&mut fs, 21);
    let saved = fs
        .lookup(home, &format!("test/.versions/{name}/a"), &test())
        .unwrap();
    for node in [saved, live] {
        let q = Replace {
            prior: version(&mut fs, node, b"old"),
            bytes: b"mine",
        };
        let want = if node == saved {
            Err(DENIED)
        } else {
            Ok(ReplaceReply { mtime_ns: LATER })
        };
        assert_eq!(fs.replace(node, q, LATER), want);
        // The saved version keeps the old contents after the file was replaced too.
        assert_eq!(read_all(&mut fs, saved), b"old");
    }
    assert_eq!(read_all(&mut fs, live), b"mine");

    // Their own numbers and no bytes: only the kind speaks against the request.
    let folder = fs.lookup(home, "test", &test()).unwrap();
    for node in [home, folder] {
        let s = fs.stat(node).unwrap();
        let q = Replace {
            prior: Prior {
                service: s.service_id,
                file: s.file_id,
                mtime_ns: s.mtime_ns,
                bytes: b"",
            },
            bytes: b"mine",
        };
        assert_eq!(fs.replace(node, q, LATER), Err(INVALID), "{node:?}");
    }
}

#[test]
fn replace_and_publish_refuse_read_only_views_before_any_lookup_or_probe() {
    let (World { mut fs, home, .. }, sys) = sealed_world();
    put(&mut fs, home, "test/f", &test(), b"x").unwrap();
    let (_, name) = point(&mut fs, 21);
    let history = fs.lookup(home, "test/.versions", &test()).unwrap();
    let saved = fs.lookup(history, &name, &test()).unwrap();
    let f = fs.lookup(saved, "f", &test()).unwrap();
    let q = Replace {
        prior: version(&mut fs, f, b"x"),
        bytes: b"y",
    };
    let commit = fs.pool().last_commit();
    let no_probe = |_| panic!("a read-only view cannot be a save destination");
    for (dir, existing, who) in [
        (history, name.as_str(), test()),
        (saved, "f", test()),
        (sys, "bin", root()),
        (home, "test", root()),
    ] {
        for name in [existing, "absent"] {
            let p = Publish {
                name,
                prior: None,
                bytes: b"",
            };
            // Even an existing snapshot must not turn a refusal into EXISTS.
            assert_eq!(fs.publish(dir, p, "stage", &who, LATER), Err(DENIED));
            assert_eq!(
                fs.publish_and_sync(dir, p, "stage", &who, LATER, no_probe),
                Err(DENIED)
            );
        }
    }
    assert_eq!(fs.replace_and_sync(f, q, LATER, no_probe), Err(DENIED));
    assert_eq!(fs.pool().last_commit(), commit);
    assert_eq!(read_all(&mut fs, f), b"x");
}

#[test]
fn replace_by_publication_never_looks_up_the_reserved_history_name() {
    let World { mut fs, home, .. } = world();
    let dir = fs.mkdir(home, "test/notes", 0o700, &test(), NOW).unwrap();
    let old = put(&mut fs, dir, "draft", &test(), b"x").unwrap();
    let prior = version(&mut fs, old, b"x");
    let commit = fs.pool().last_commit();
    for (name, stage) in [(".versions", "stage"), ("draft", ".versions")] {
        for prior in [None, Some(prior)] {
            let q = Publish {
                name,
                prior,
                bytes: b"y",
            };
            assert_eq!(
                fs.publish(dir, q, stage, &test(), LATER),
                Err(sumi_proto::BAD_PATH)
            );
            let no_probe = |_| panic!("a reserved name is never a publication target");
            assert_eq!(
                fs.publish_and_sync(dir, q, stage, &test(), LATER, no_probe),
                Err(sumi_proto::BAD_PATH)
            );
        }
    }
    assert_eq!(fs.pool().last_commit(), commit);
    assert_eq!(read_all(&mut fs, old), b"x");
    assert_eq!(fs.lookup(dir, "stage", &test()), Err(NOT_FOUND));
}

#[test]
fn replace_is_one_change_for_a_watcher() {
    let World { mut fs, tmp, .. } = world();
    let d = fs.mkdir(tmp, "d", 0o755, &test(), NOW).unwrap();
    let old = vec![7; LIMIT];
    let f = put(&mut fs, d, "f", &test(), &old).unwrap();
    let mut seq = register(&mut fs, 11, d, &test());
    let q = Replace {
        prior: version(&mut fs, f, &old),
        bytes: b"new",
    };
    fs.replace(f, q, LATER).unwrap();
    let e = next(&mut fs, 11, d, &mut seq);
    assert_eq!((e.op, e.name.as_str()), (w::CHANGE, "f"));
    let wait = |seq| w::Request {
        op: w::WAIT,
        seq,
        cursor: 0,
    };
    assert_eq!(fs.watch(11, d, &test(), wait(seq)), Ok(None));
    // A refusal is none.
    assert_eq!(fs.replace(f, q, LATER), Err(BUSY));
    assert_eq!(fs.watch(11, d, &test(), wait(seq)), Ok(None));
}

/// A copy that running programs map (K11) keeps the old contents; the next one asked for has
/// the new.
#[test]
fn replace_leaves_frozen_copies_alone() {
    let World { mut fs, tmp, .. } = world();
    let f = put(&mut fs, tmp, "f", &test(), b"old").unwrap();
    fs.set_mode(tmp, "f", 0o755, &test(), NOW).unwrap();
    let ask = |fs: &mut Fs<SimDisk>| {
        let v = fs.version_of(f, &test(), Ask::Snapshot).unwrap();
        (v.key, v.size)
    };
    let before = ask(&mut fs);
    assert_eq!(ask(&mut fs), before);
    let q = Replace {
        prior: version(&mut fs, f, b"old"),
        bytes: b"newer",
    };
    fs.replace(f, q, LATER).unwrap();
    let after = ask(&mut fs);
    assert_ne!(after.0, before.0);
    assert_eq!((before.1, after.1), (3, 5));
}

/// As `kurafsd` runs it: a pool without room answers `NO_SPACE` and the file is as it was, also
/// after the next mount; with room again the same request goes through.
#[test]
fn replace_without_room_keeps_the_old_contents() {
    let (mut fs, tmp) = small_world();
    let old = vec![7; LIMIT];
    let new = vec![8; LIMIT];
    let f = put(&mut fs, tmp, "f", &test(), &old).unwrap();
    fs.commit(NOW).unwrap();
    let q = Replace {
        prior: version(&mut fs, f, &old),
        bytes: &new,
    };
    let before = state(&mut fs, f);
    let mut size = 1 << 20;
    let mut files = 0;
    while size >= PAGE {
        match put_mib(&mut fs, tmp, &format!("x{files}"), &vec![9; size], NOW) {
            Ok(_) => files += 1,
            Err(s) => {
                assert_eq!(s, NO_SPACE);
                size /= 2;
            }
        }
    }
    assert_eq!(
        fs.with_room(LATER, |fs| fs.replace(f, q, LATER)),
        Err(NO_SPACE)
    );
    assert!(!fs.pool().is_failed());
    assert_eq!(state(&mut fs, f), before);
    let mut fs = reopen(fs);
    assert_eq!(state(&mut fs, f), before);
    for i in 0..files {
        fs.with_room(NOW, |fs| fs.unlink(tmp, &format!("x{i}"), &test(), NOW))
            .unwrap();
    }
    // The room comes back once the keep lets go of it.
    for i in 1..=70 {
        fs.commit(NOW + i * 30_000_000_000).unwrap();
    }
    assert!(fs.with_room(LATER, |fs| fs.replace(f, q, LATER)).is_ok());
    assert_eq!(read_all(&mut fs, f), new);
}

/// `with_room` may ask twice, with a commit between. The second time compares again.
#[test]
fn replace_asked_again_compares_again() {
    for changed in [false, true] {
        let World { mut fs, tmp, .. } = world();
        let f = put(&mut fs, tmp, "f", &test(), b"hello").unwrap();
        let g = put(&mut fs, tmp, "g", &test(), b"").unwrap();
        fs.commit(NOW).unwrap();
        let q = Replace {
            prior: version(&mut fs, f, b"hello"),
            bytes: b"mine",
        };
        exhaust(&mut fs, g, &test());
        let mut tries = 0;
        let r = fs.with_room(LATER, |fs| {
            tries += 1;
            if changed && tries == 2 {
                fs.write(f, 0, b"other", NOW)?;
            }
            fs.replace(f, q, LATER)
        });
        assert_eq!(tries, 2);
        let (answer, bytes) = if changed {
            (Err(BUSY), b"other".as_slice())
        } else {
            (Ok(ReplaceReply { mtime_ns: LATER }), b"mine".as_slice())
        };
        assert_eq!(r, answer);
        assert_eq!(read_all(&mut fs, f), bytes);
    }
}

/// What `kurafsd` answers as done is on the disk: any cut after the `sync` finds the new
/// contents, whole. Without the `sync` a cut finds the old, whole.
#[test]
fn replace_and_sync_survive_a_power_cut() {
    let old = vec![7; LIMIT];
    let new = vec![8; LIMIT - 1];
    for synced in [false, true] {
        for seed in 1..=8 {
            let World { mut fs, home, .. } = world();
            let f = put(&mut fs, home, "test/f", &test(), &old).unwrap();
            fs.sync(NOW).unwrap();
            let q = Replace {
                prior: version(&mut fs, f, &old),
                bytes: &new,
            };
            if synced {
                assert_eq!(
                    fs.replace_and_sync(f, q, LATER, sumi_ramfs::heap_room_for),
                    Ok(ReplaceReply { mtime_ns: LATER })
                );
            } else {
                fs.with_room(LATER, |fs| fs.replace(f, q, LATER)).unwrap();
            }
            let disk = fs.into_pool().into_disk().power_cut(&mut Rng::new(seed));
            let pool = Pool::open(disk, Mode::ReadWrite).unwrap();
            let mut fs = Fs::new(pool, POOL_UUID, test_uuid);
            let want = if synced { &new } else { &old };
            assert_eq!(read_all(&mut fs, f), *want, "synced {synced}, seed {seed}");
        }
    }
}

/// The one uncertain answer: the disk refuses the flush. `IO`, and the pool takes no more
/// changes, so nobody is told that a later save worked.
#[test]
fn replace_with_a_failed_sync_is_io() {
    let (mut fs, f, fail) = flaky_world();
    let q = Replace {
        prior: version(&mut fs, f, b""),
        bytes: b"mine",
    };
    fail.set(true);
    assert_eq!(
        fs.replace_and_sync(f, q, LATER, sumi_ramfs::heap_room_for),
        Err(IO)
    );
    assert!(fs.pool().is_failed());
    let q = Replace {
        prior: Prior {
            mtime_ns: LATER,
            bytes: b"mine",
            ..q.prior
        },
        bytes: b"again",
    };
    assert_eq!(
        fs.replace_and_sync(f, q, LATER, sumi_ramfs::heap_room_for),
        Err(IO)
    );
}

/// A save that the quota itself refuses drops no version: other people's room is not short.
#[test]
fn replace_over_the_quota_keeps_the_versions() {
    let World { mut fs, home, .. } = world();
    let f = put(&mut fs, home, "test/f", &test(), b"hello").unwrap();
    let v = fs.pool_mut().volume("home/test").unwrap().unwrap();
    let mut timer = Cadence::default();
    fs.commit(NOW).unwrap();
    while fs.pool().snapshots(v).unwrap().is_empty() {
        fs.history_tick(&mut timer, NOW, Mono(0)).unwrap();
    }
    let limits = Limits {
        limit: 64 << 10,
        ..Default::default()
    };
    fs.pool_mut().set_limits(v, limits, NOW).unwrap();
    let new = vec![8; LIMIT];
    let q = Replace {
        prior: version(&mut fs, f, b"hello"),
        bytes: &new,
    };
    let before = state(&mut fs, f);
    for _ in 0..3 {
        assert_eq!(
            fs.with_room(LATER, |fs| fs.replace(f, q, LATER)),
            Err(NO_SPACE)
        );
    }
    assert_eq!(state(&mut fs, f), before);
    assert_eq!(fs.pool().snapshots(v).unwrap().len(), 1);
}
