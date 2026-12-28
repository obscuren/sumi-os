//! Isolated admission. Dirty nodes, pending releases and allocator reservations
//! belong to the same generation. Nothing in the trial can write the real disk.
use super::*;
use crate::{VolId, data::Releases, quota::Trial};

impl<D: Disk> Pool<D> {
    /// Extra heap to probe before a whole-file change and its synchronous commit.
    /// Admission clones this generation and writes a private disk overlay, including
    /// other volumes' changes. Successive trials do not overlap. This estimate takes
    /// no reservations and never reads the disk or changes the pressure policy.
    pub fn save_projection_bytes(
        &self,
        vol: VolId,
        prior_bytes: usize,
        new_bytes: usize,
    ) -> Result<usize, Error> {
        let limited = self.limits(vol)?.limit != 0;
        let mut commit = self.save_commit_bytes();

        // One old extent per page at most. Allow for shared references, and
        // for the create, write and rename of a publication as well as a replace.
        let old = prior_bytes.div_ceil(BLOCK) as u64;
        let new = new_bytes.div_ceil(BLOCK) as u64;
        let releases = Releases {
            total: old,
            shared: if self.ro_compat & CLONE_RO != 0 {
                old
            } else {
                0
            },
        };
        let change = self.volume_asks(vol, Need::call(new, old), releases)?;
        let name = self.volume_need(vol, Need::call(0, 0), 0)?;
        let space = self.store.space();
        let mut meta =
            u128::from(space.reserved().meta) + u128::from(change.meta) + 2 * u128::from(name.meta);
        if self.has_background_work() {
            meta += u128::from(crate::snapshot::SHARED_STEP_META);
        }
        // Even without snapshots, writing the pool tree can load and
        // split cold nodes. A sync also inserts earlier releases into
        // the retention trees. Count the reserved paths for both, at
        // the same rate as NodeCache::projection_bytes.
        commit += meta * 5 * BLOCK as u128;
        if !limited {
            return usize::try_from(commit).map_err(|_| Error::NoSpace);
        }

        // Dirty page copies, up to two writes per page in Trial::writes, and
        // their maps. Metadata is mirrored too. Allow another block for indexes
        // and work buffers per metadata block. Count already decoded nodes apart.
        let dirty = u128::from(self.dirty_blocks()) + u128::from(new);
        let work = (4 * dirty + 3 * meta) * BLOCK as u128;
        // The allocator copies one bitmap per chunk, the pending indexes by
        // commit and address, and the wipe flags.
        let chunks = self.store.chunks().iter().count() as u128;
        let maps = chunks * (bitmap_bytes(self.label.chunk_blocks) + BLOCK) as u128
            + space.pending().len() as u128 * 256;
        let bytes = commit
            + self.cache.projection_bytes() as u128
            + self.history.projection_bytes()
            + self.vols.projection_bytes()
            + work
            + maps;
        usize::try_from(bytes).map_err(|_| Error::NoSpace)
    }

    /// Work shared by every volume, even when the target needs no quota trial.
    /// Count without allocating. The admission decision and the disk are unchanged.
    fn save_commit_bytes(&self) -> u128 {
        let mut protected = 0u128;
        let mut cuts = 0;
        let mut files = 0u128;
        // A dirty tree node may also retire its previous on-disk node.
        let mut retiring = self.cache.dirty_len() as u128;
        for (&id, v) in &self.vols.live {
            files += v.data.len() as u128;
            retiring += v.let_go.len() as u128;
            if v.room.reserve != 0 {
                protected += 1;
                let rows = self.history.catalogue.rows.range((id, 0)..=(id, u64::MAX));
                cuts = cuts.max(rows.count());
            }
        }
        // write_data and write_volumes collect volume and file IDs. The
        // bitmap and chunk passes also collect current and removed chunks.
        // Allow for Vec growth even when there is no quota trial.
        let ids = self.vols.live.len() as u128 * 32 + files * 64;
        let chunks =
            self.store.chunks().iter().count() as u128 * 128 + self.chunk_items.len() as u128 * 32;
        // install_policy rebuilds the guarantees and measures one reserved
        // volume at a time. Each snapshot can enter two maps and one set.
        // Allow for underfilled B-tree nodes and allocator overhead.
        // A measurement also collects the roots of detached ranges.
        let roots = self.history.records.ranges.len() as u128 * 2 * size_of::<BlockPtr>() as u128;
        let policy = protected * 256 + cuts as u128 * 512 + roots;
        // release_upto collects due extents, including wipe work and failures.
        let pending = self.store.space().pending().len() as u128 * 256;
        // A commit can also drain a dead volume. Keep room for the pointer
        // vectors, both pending indexes, wipe flags and the encoded list.
        // with_room can commit once before the retry and sync once after it.
        if self.vols.has_dead() {
            retiring += 2 * u128::from(crate::volume::VOLUME_FREE_PER_COMMIT);
        }
        ids + chunks + policy + pending + retiring * 512
    }

    pub(crate) fn trial(&mut self) -> Pool<Trial<'_>> {
        self.view_with(Store::fork)
    }
    fn view_with<'a, T: Disk>(
        &'a mut self,
        f: impl FnOnce(&'a mut Store<D>) -> Store<T>,
    ) -> Pool<T> {
        Pool {
            policy: self.policy.for_trial(),
            // Project the same releases without extending the hold.
            // Shortening in a trial invalidates only its own weak link.
            scrub: self.scrub.clone(),
            saved_slots: Default::default(),
            store: f(&mut self.store),
            cache: self.cache.clone(),
            chunk_tree: self.chunk_tree.clone(),
            pool_tree: self.pool_tree.clone(),
            vols: self.vols.clone(),
            history: self.history.clone(),
            label: self.label,
            ring: self.ring.clone(),
            last_slot: self.last_slot.clone(),
            devices: self.devices.clone(),
            chunk_items: self.chunk_items.clone(),
            pend_items: self.pend_items.clone(),
            freed_lists: self.freed_lists.clone(),
            pend_new: self.pend_new.clone(),
            dirty_chunks: self.dirty_chunks.clone(),
            unread_bitmaps: self.unread_bitmaps.clone(),
            mode: self.mode,
            last: self.last,
            time: self.time,
            clock: self.clock,
            next: self.next,
            compat: self.compat,
            ro_compat: self.ro_compat,
            pend_synced: self.pend_synced,
            failed: self.failed,
            shorten_due: self.shorten_due,
            space_rebuilt: self.space_rebuilt,
            freed_pages: self.freed_pages,
            install: self.install,
            #[cfg(test)]
            fallbacks: 0,
            events: Vec::new(),
        }
    }
}

impl<D: Disk + Clone> Pool<D> {
    pub(crate) fn scan_view<T: Disk>(&mut self, wrap: impl FnOnce(D) -> T) -> Pool<T> {
        let mut view = self.view_with(|s| s.map_reader(wrap));
        view.mode = Mode::ReadOnly;
        view.history.discard_reader_pins();
        view
    }

    /// A repair must cancel before reading again if the writer changes
    /// cut or session. The view pins no root. Its read-only disk clone
    /// must refer to the same serialized device.
    pub(crate) fn repair_read_view(&mut self) -> Result<Self, Error> {
        if self.uncommitted() || self.space_rebuilt.is_some() {
            return Err(Error::Busy);
        }
        let mut view = self.checked_read_view()?;
        view.history.discard_reader_pins();
        Ok(view)
    }

    /// Capture the accepted state for the duration of a single recovery
    /// request. The caller must drop this view before resuming normal work.
    /// No background work, purge, rewind shortening or unrelated writer is
    /// allowed in that interval. Both new generations retain the base root.
    /// The disk clone must point to the same serialized device.
    pub fn recovery_read_view(&mut self) -> Result<Self, Error> {
        self.checked_read_view()
    }

    fn checked_read_view(&mut self) -> Result<Self, Error> {
        self.writable()?;
        if self.has_background_work() || self.ring.blind() || !self.store.space().held().is_empty()
        {
            return Err(Error::Busy);
        }
        let mut other = self.view_with(Store::reader);
        other.mode = Mode::ReadOnly;
        Ok(other)
    }
}
impl Pool<Trial<'_>> {
    pub(crate) fn materialise(&mut self) -> Result<(), Error> {
        if self.uncommitted() {
            let n = self.next_commit()?;
            self.step_work(n)?;
            self.write_trees(n)?;
        }
        Ok(())
    }
}
