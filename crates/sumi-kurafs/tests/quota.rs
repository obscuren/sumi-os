//! Measure only the uncached query in this test binary. The pool, including its
//! simulated disk, is already resident when the measurement starts.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use sumi_kurafs::{
    BLOCK, FormatOptions, ObjKind, Owner, Pool, ROOT_OBJ, SnapshotKind, SnapshotRequest,
    VolumeKind, quota::POINT_BYTES, sim::SimDisk,
};

struct Counting;
thread_local! {
    static MEASURE: Cell<Option<(isize, isize)>> = const { Cell::new(None) };
}

fn count(delta: isize) {
    let _ = MEASURE.try_with(|m| {
        if let Some((live, peak)) = m.get() {
            let next = live.saturating_add(delta);
            m.set(Some((next, peak.max(next))));
        }
    });
}

// SAFETY: Layout and pointer pass through unchanged. Counting uses no allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: Forward the caller's layout.
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            count(layout.size() as isize);
        }
        p
    }

    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        // SAFETY: All allocations above are System allocations.
        unsafe { System.dealloc(p, layout) };
        count(-(layout.size() as isize));
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn a_save_counts_the_volume_list_even_on_a_clean_pool() {
    let opts = FormatOptions {
        pool_uuid: [1; 16],
        device_uuid: [2; 16],
        install_uuid: [3; 16],
        now_ns: 1,
    };
    let mut pool = Pool::format(SimDisk::new(64 << 20), &opts).unwrap();
    let owner = Owner {
        uid: 501,
        gid: 501,
        mode: 0o700,
    };
    let mut now = 1;
    let mut previous = None;
    for batch in 0..2 {
        for i in batch * 256 + 1..=batch * 256 + 256 {
            let id = (i as u128).to_le_bytes();
            pool.create_volume(&format!("v{i}"), id, VolumeKind::File, owner, now)
                .unwrap();
            if i % 16 == 0 {
                pool.commit(now).unwrap();
            }
        }
        // Move every retained root past the creation work.
        for _ in 0..70 {
            now += 301_000_000_000;
            pool.commit(now).unwrap();
        }
        assert_eq!(pool.usage().pending_blocks, 0);
        let target = pool.volume("v1").unwrap().unwrap();
        let bytes = pool.save_projection_bytes(target, 1, 1).unwrap();
        let volumes = (batch + 1) * 256;
        // The metadata allowance changes by whole decoded nodes. In this
        // clean fixture the combined ID and chunk allowances fit in one
        // such node, so compare those separately from the tree paths.
        let node = 5 * sumi_kurafs::BLOCK;
        let paths = (64 + 3 * sumi_kurafs::RESERVE_PER_OP as usize + 2) * node;
        assert!(
            bytes >= paths + volumes * size_of::<u64>(),
            "{volumes} volumes, {bytes} bytes"
        );
        let lists = bytes % node;
        assert!(lists >= volumes * size_of::<u64>());
        if let Some(first) = previous {
            assert!(lists >= first + 256 * size_of::<u64>());
        }
        previous = Some(lists);
    }
}

#[test]
fn one_snapshot_with_many_distinct_lifetimes() {
    const PAGES: usize = 1024;
    let opts = FormatOptions {
        pool_uuid: [1; 16],
        device_uuid: [2; 16],
        install_uuid: [3; 16],
        now_ns: 1,
    };
    let mut pool = Pool::format(SimDisk::new(64 << 20), &opts).unwrap();
    let owner = Owner {
        uid: 501,
        gid: 501,
        mode: 0o700,
    };
    let v = pool
        .create_volume("v", [4; 16], VolumeKind::File, owner, 1)
        .unwrap();
    let f = pool
        .create(v, ROOT_OBJ, b"f", ObjKind::File, owner, 1)
        .unwrap();
    // Each sparse page has a different birth. One snapshot keeps all of them.
    let mut now = 1;
    for i in 0..PAGES {
        now += 10_000_000_000;
        pool.write(v, f, (2 * i * BLOCK) as u64, &[7; BLOCK], now)
            .unwrap();
        pool.commit(now).unwrap();
    }
    let before = pool.volume_usage(v, pool.last_commit()).unwrap();
    let request = SnapshotRequest {
        members: &[v],
        principal: 501,
        set: [5; 16],
        kind: SnapshotKind::Manual,
        label: b"",
        utc_ns: Some(now),
        bucket: 0,
    };
    let saved = pool
        .create_snapshot_set(request, now, || Ok([6; 16]))
        .unwrap();
    pool.replace_contents(v, f, b"", now).unwrap();
    pool.commit(now).unwrap();
    for _ in 0..=PAGES {
        if !pool.has_background_work() {
            break;
        }
        now += 10_000_000_000;
        pool.commit(now).unwrap();
    }
    assert!(!pool.has_background_work());

    MEASURE.set(Some((0, 0)));
    let result = pool.volume_usage(v, pool.last_commit());
    let (_, peak) = MEASURE.take().unwrap();
    let u = result.unwrap();
    println!("{PAGES} lifetimes, peak={peak} bytes, before={before:?}, after={u:?}");
    assert_eq!(u.logical, 0);
    assert_eq!(u.live, 2 * BLOCK as u64);
    assert_eq!(u.history, before.live);
    assert_eq!(u.unique.len(), 1);
    assert_eq!(u.unique[&saved.members[0].number], before.live);
    assert_eq!(u.catalogue, POINT_BYTES);
    assert_eq!(u.charged(), u.live + before.live + POINT_BYTES);
    assert_eq!((u.automatic, u.draining, u.settling, u.jobs), (0, 0, 0, 0));
    // An uncached query reads whole metadata blocks. The entire query must
    // fit in less than the bare keys and byte totals of an entry per lifetime.
    assert!(peak >= BLOCK as isize);
    assert!((peak as usize) < PAGES * size_of::<(u64, u64, u64)>());
}
