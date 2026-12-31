//! Single-flight cache for the Songs browser.

use crate::songs_filter::{Collection, SongsFilterOptions, now_ms};
use crate::songs_index::{OsuDbFingerprint, SongsIndex, build_songs_index_from_cache, collection_db_stamp, read_collection_db};
use crate::songs_list::SongsList;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};

#[derive(Default)]
struct CacheState {
    ready: Option<Arc<SongsIndex>>,
    ready_gen: u64,
    generation: u64,
    in_flight: Option<(u64, PathBuf)>,
}

type StampedCollections = (OsuDbFingerprint, Arc<Vec<Collection>>);

/// Thread-safe, generation-guarded single-flight cache for the Start Screen Songs index.
#[derive(Clone)]
pub struct SongsIndexCache {
    data_root: PathBuf,
    inner: Arc<(Mutex<CacheState>, Condvar)>,
    write_lock: Arc<Mutex<()>>,
    /// `collection.db`, re-read only when its size or mtime changes.
    collections: Arc<Mutex<Option<StampedCollections>>>,
}

struct BuildGuard<'a> {
    inner: &'a (Mutex<CacheState>, Condvar),
    my_gen: u64,
}

impl Drop for BuildGuard<'_> {
    fn drop(&mut self) {
        let Ok(mut state) = self.inner.0.lock() else {
            self.inner.1.notify_all();
            return;
        };
        if state.in_flight.as_ref().is_some_and(|(g, _)| *g == self.my_gen) {
            state.in_flight = None;
        }
        self.inner.1.notify_all();
    }
}

impl SongsIndexCache {
    pub fn new(data_root: PathBuf) -> Self {
        Self {
            data_root,
            inner: Arc::new((Mutex::new(CacheState::default()), Condvar::new())),
            write_lock: Arc::new(Mutex::new(())),
            collections: Arc::new(Mutex::new(None)),
        }
    }

    pub fn invalidate(&self) {
        let mut state = self.inner.0.lock().unwrap_or_else(|e| e.into_inner());
        state.generation = state.generation.wrapping_add(1);
        state.ready = None;
        state.ready_gen = 0;
        state.in_flight = None;
        self.inner.1.notify_all();
    }

    /// The next [`Self::list`] looks for changed mapset folders, also when the Songs folder itself
    /// has not changed.
    pub fn expire(&self) {
        self.invalidate();
    }

    pub fn entries_for(&self, songs_dir: &Path) -> Arc<SongsIndex> {
        self.get_or_build_with(songs_dir, false, build_songs_index_from_cache)
    }

    /// Every match of the search as rows that share the index: for a list that draws only what is
    /// on screen. No file is looked at (see [`SongsList`]). Call it on a worker: a first call
    /// builds the index.
    pub fn list(&self, songs_dir: &Path, query: &str, refresh: bool, filters: &SongsFilterOptions) -> SongsList {
        let index = self.get_or_build_with(songs_dir, refresh, build_songs_index_from_cache);
        SongsList::new(index, query, filters, &self.collections_for(songs_dir), now_ms())
    }

    fn collections_for(&self, songs_dir: &Path) -> Arc<Vec<Collection>> {
        let Some(stamp) = collection_db_stamp(songs_dir) else {
            return Arc::default();
        };
        let mut slot = self.collections.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((prev, list)) = slot.as_ref()
            && *prev == stamp
        {
            return list.clone();
        }
        let list = Arc::new(read_collection_db(&stamp.path));
        *slot = Some((stamp, list.clone()));
        list
    }

    fn get_or_build_with<F>(&self, songs_dir: &Path, refresh: bool, builder: F) -> Arc<SongsIndex>
    where
        F: FnOnce(&Path, &Path, bool) -> (SongsIndex, bool),
    {
        if !refresh {
            let candidate = {
                let state = self.inner.0.lock().unwrap_or_else(|e| e.into_inner());
                state.ready.as_ref().filter(|idx| idx.songs_dir == songs_dir).cloned()
            };
            if let Some(idx) = candidate
                && idx.is_fresh()
            {
                return idx;
            }
        }

        let mut waited_for_gen: Option<u64> = None;
        let (my_gen, _guard) = loop {
            let mut state = self.inner.0.lock().unwrap_or_else(|e| e.into_inner());
            if !refresh
                && let Some(expected) = waited_for_gen
                && state.ready_gen >= expected
                && let Some(idx) = state.ready.as_ref().filter(|idx| idx.songs_dir == songs_dir)
            {
                return Arc::clone(idx);
            }
            if !refresh
                && let Some((in_flight_gen, ref dir)) = state.in_flight
                && dir == songs_dir
            {
                waited_for_gen = Some(in_flight_gen);
                state = self.inner.1.wait(state).unwrap_or_else(|e| e.into_inner());
                continue;
            }
            state.generation = state.generation.wrapping_add(1);
            let my_gen = state.generation;
            state.in_flight = Some((my_gen, songs_dir.to_path_buf()));
            break (my_gen, BuildGuard { inner: &self.inner, my_gen });
        };

        let (index, needs_save) = builder(songs_dir, &self.data_root, refresh);
        let arc = Arc::new(index);
        let should_save = {
            let mut state = self.inner.0.lock().unwrap_or_else(|e| e.into_inner());
            if state.generation != my_gen {
                return Arc::clone(&arc);
            }
            state.ready = Some(Arc::clone(&arc));
            state.ready_gen = my_gen;
            if state.in_flight.as_ref().is_some_and(|(g, _)| *g == my_gen) {
                state.in_flight = None;
            }
            self.inner.1.notify_all();
            needs_save
        };
        if should_save {
            self.save_if_current(&arc, my_gen);
        }
        arc
    }

    fn save_if_current(&self, index: &SongsIndex, expected_gen: u64) {
        let _write_guard = self.write_lock.lock().unwrap_or_else(|e| e.into_inner());
        let current_gen = self.inner.0.lock().unwrap_or_else(|e| e.into_inner()).generation;
        if current_gen == expected_gen {
            let _ = index.save_to_cache(&self.data_root);
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-songs/unit/cache_songs_index_cache_tests.rs"]
mod songs_index_cache_tests;
