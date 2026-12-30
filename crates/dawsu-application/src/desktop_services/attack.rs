//! Analysis for a filtered browser query. Only the background worker takes the cache lock.
use crate::media_pool::{MediaSampleEntry, resolve_media_path};
use crate::media_pool_query::MediaQueryRow;
use dawsu_audio::{AudioClip, decode_prefix_with_cancel};
pub use dawsu_sample_analysis::attack_match::AttackWave;
use dawsu_sample_analysis::attack_match::{Attack, measure};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

const MAX_FILES: usize = 512;
const MAX_FRAMES: usize = 480_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttackQuery {
    pub root: PathBuf,
    pub anchor: String,
    pub window_ms: u32,
    pub limit_ms: u32,
}

#[derive(Default)]
pub struct AttackReport {
    pub unknown: usize,
    pub skipped: usize,
    pub anchor_unknown: bool,
    pub reference: Option<AttackWave>,
    pub matches: HashMap<usize, AttackWave>,
    pub too_long: usize,
}

#[derive(Default)]
struct Descriptors {
    // Limit and anchor affect ranking only. The enclosing browser query keys both.
    source: Option<(PathBuf, u64, u32)>,
    by_index: HashMap<usize, Option<Attack>>,
}

#[derive(Default, Clone)]
pub struct AttackCache(Arc<Mutex<Descriptors>>);

pub struct CancelAttack(Arc<AtomicBool>);
impl Drop for CancelAttack {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub struct AttackWork {
    cache: AttackCache,
    cancelled: Arc<AtomicBool>,
    query: AttackQuery,
    revision: u64,
    lanes: HashMap<String, Arc<AudioClip>>,
}

impl AttackCache {
    pub fn prepare(&self, query: AttackQuery, revision: u64, lanes: HashMap<String, Arc<AudioClip>>) -> (CancelAttack, AttackWork) {
        let cancelled = Arc::new(AtomicBool::new(false));
        (CancelAttack(cancelled.clone()), AttackWork { cache: self.clone(), cancelled, query, revision, lanes })
    }
}

impl AttackWork {
    fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    fn analyze(&self, entry: &MediaSampleEntry) -> Option<Attack> {
        let clip = if let Some(clip) = self.lanes.get(&entry.rel_path) {
            clip.clone()
        } else {
            if entry.size_bytes == 0 || entry.size_bytes > 32 * 1024 * 1024 || entry.channels > 8 {
                return None;
            }
            let path = resolve_media_path(&self.query.root, &entry.rel_path).ok()?;
            let unchanged = || {
                let meta = std::fs::metadata(&path).ok()?;
                let modified = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i128;
                (meta.len() == entry.size_bytes && modified == entry.mtime_ms).then_some(())
            };
            unchanged()?;
            let clip = decode_prefix_with_cancel(&path, MAX_FRAMES + 1, &|| self.cancelled()).ok()?;
            unchanged()?;
            // A broken stream may stop before the indexed duration.
            if clip.duration_ms() + 1. < entry.duration_ms {
                return None;
            }
            clip
        };
        if clip.samples.len() > MAX_FRAMES * clip.channels.max(1) || self.cancelled() {
            return None;
        }
        measure(&clip, self.query.window_ms)
    }

    /// Run on the query thread, never as part of a synchronous fallback.
    pub fn rank(&self, entries: &[MediaSampleEntry], rows: &mut Vec<MediaQueryRow>) -> AttackReport {
        let mut report = AttackReport::default();
        let mut cache = self.cache.0.lock().unwrap_or_else(|e| e.into_inner());
        if self.cancelled() {
            rows.clear();
            return report;
        }
        let source = Some((self.query.root.clone(), self.revision, self.query.window_ms));
        if cache.source != source {
            *cache = Descriptors { source, ..Default::default() };
        }
        let mut descriptor = |i: usize| {
            if let Some(d) = cache.by_index.get(&i) {
                return d.clone();
            }
            let d = self.analyze(&entries[i]);
            if !self.cancelled() {
                if cache.by_index.len() >= 4096 {
                    cache.by_index.clear();
                }
                cache.by_index.insert(i, d.clone());
            }
            d
        };
        let anchor = entries.iter().position(|e| e.rel_path == self.query.anchor);
        let Some(reference) = anchor.and_then(&mut descriptor) else {
            report.anchor_unknown = true;
            rows.clear();
            return report;
        };
        report.reference = Some(reference.wave.clone());
        rows.retain(|row| Some(row.entry_index) != anchor);
        report.skipped = rows.len().saturating_sub(MAX_FILES);
        rows.truncate(MAX_FILES);
        rows.retain_mut(|row| {
            if self.cancelled() {
                return false;
            }
            let Some(d) = descriptor(row.entry_index) else {
                report.unknown += 1;
                return false;
            };
            if d.wave.duration_ms > f64::from(self.query.limit_ms) {
                report.too_long += 1;
                return false;
            }
            row.similarity = Some(reference.similarity(&d));
            report.matches.insert(row.entry_index, d.wave);
            true
        });
        rows.sort_by(|a, b| b.similarity.partial_cmp(&a.similarity).unwrap_or(std::cmp::Ordering::Equal));
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media_pool::AudioCodec;

    #[test]
    fn attack_match_rejects_truncated_file_even_with_a_short_hit() {
        let scratch = dawsu_test_support::Scratch::new("attack-cap");
        let path = scratch.path("long.wav");
        let mut pcm = vec![0; MAX_FRAMES + 100];
        pcm[..4320].fill(4000);
        std::fs::write(&path, dawsu_test_support::wav16(48000, 1, &pcm)).unwrap();
        let meta = std::fs::metadata(&path).unwrap();
        let entry = MediaSampleEntry {
            rel_path: "long.wav".into(),
            file_name: "long.wav".into(),
            size_bytes: meta.len(),
            mtime_ms: meta.modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i128,
            sample_rate: 48000,
            channels: 1,
            bit_depth: Some(16),
            title: None,
            codec: AudioCodec::Wav,
            // Even when the header has no useful duration, a capped prefix cannot prove a short tail.
            duration_ms: 0.,
        };
        let request = AttackQuery { root: path.parent().unwrap().to_owned(), anchor: entry.rel_path.clone(), window_ms: 25, limit_ms: 100 };
        let (_guard, work) = AttackCache::default().prepare(request, 1, HashMap::new());
        assert!(work.analyze(&entry).is_none());
    }

    #[test]
    fn attack_match_limit_revision_cancel_and_incomplete_evidence() {
        let cache = AttackCache::default();
        let query = AttackQuery { root: "kit".into(), anchor: "source".into(), window_ms: 25, limit_ms: 100 };
        let files = ["source", "short", "ring", "silent", "truncated"].map(|name| MediaSampleEntry {
            rel_path: name.into(),
            file_name: name.into(),
            size_bytes: 0,
            mtime_ms: 0,
            sample_rate: 48000,
            channels: 1,
            bit_depth: None,
            title: None,
            codec: AudioCodec::Wav,
            duration_ms: 0.,
        });
        let lanes = || {
            files
                .iter()
                .zip([10320, 4320, 10320, 0, MAX_FRAMES + 1])
                .map(|(e, n)| {
                    let mut samples = vec![0.; n.max(14400)];
                    samples[..n].fill(0.1);
                    (e.rel_path.clone(), Arc::new(AudioClip { samples, channels: 1, sample_rate: 48000 }))
                })
                .collect()
        };
        let rows = || (0..files.len()).map(|entry_index| MediaQueryRow { entry_index, tag: "keep".into(), similarity: None }).collect::<Vec<_>>();
        let (_guard, work) = cache.prepare(query.clone(), 1, lanes());
        let mut found = rows();
        assert_eq!(work.rank(&files, &mut found).unknown, 2);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].entry_index, found[0].tag.as_str()), (1, "keep"));
        let (_guard, work) = cache.prepare(AttackQuery { limit_ms: 220, ..query.clone() }, 1, HashMap::new());
        let mut found = rows();
        work.rank(&files, &mut found);
        assert_eq!(found.len(), 2);
        let mut many = vec![found[0].clone(); MAX_FILES + 7];
        assert_eq!(work.rank(&files, &mut many).skipped, 7);
        assert_eq!(many.len(), MAX_FILES);
        let (guard, work) = cache.prepare(query.clone(), 2, lanes());
        drop(guard);
        let mut found = rows();
        work.rank(&files, &mut found);
        assert!(found.is_empty());
        for (request, revision) in [(query.clone(), 2), (AttackQuery { window_ms: 45, ..query.clone() }, 1), (AttackQuery { root: "new".into(), ..query }, 1)] {
            let (_guard, work) = cache.prepare(request, revision, HashMap::new());
            assert!(work.rank(&files, &mut rows()).anchor_unknown);
        }
    }
}
