//! Pre-allocated, lock-free multi-strip audio FX routing and PDC graph.

use crate::mixer::{Mixer, sanitize_live_sample};
use crate::pdc;

pub const STRIP_DRY: u32 = 0;
pub const STRIP_SONG: u32 = 1;
pub const STRIP_HITSOUNDS: u32 = 2;
pub const STRIP_MASTER: u32 = 3;
pub const STRIP_LANE_BASE: u32 = 16;

const MAX_DYNAMIC_PDC_DELAY: u32 = 8192;

/// Real-time stereo audio effect processor inserted on a mixer strip or bus.
///
/// Implementations run on the audio output thread and must not block, lock, or allocate.
pub trait AudioEffectProcessor: Send {
    #[allow(clippy::too_many_arguments)]
    fn process_block(&mut self, left: &mut [f32], right: &mut [f32], sample_rate: u32, is_playing: bool, position_ms: f64, speed: f64, bypassed: bool);

    fn latency_samples(&self) -> u32 {
        0
    }

    fn wet_dry(&self) -> f32 {
        1.0
    }

    fn is_bypassed(&self) -> bool {
        false
    }

    /// Returns `true` once after the plug-in reports a dynamic latency change (`kLatencyChanged`).
    fn take_latency_changed(&mut self) -> bool {
        false
    }

    /// Called on stop, seek, or cycle wrap to flush effect tail buffers.
    fn reset(&mut self) {}
}

/// Specification for one insert effect slot built off the audio thread.
pub struct FxInsertSpec {
    pub processor: Box<dyn AudioEffectProcessor>,
}

impl FxInsertSpec {
    pub fn new(processor: Box<dyn AudioEffectProcessor>) -> Self {
        Self { processor }
    }
}

/// Specification for one strip/bus node in a [`MixerFxGraph`].
pub struct FxStripSpec {
    pub id: u32,
    pub inserts: Vec<FxInsertSpec>,
    /// Directed routing outputs `(target_strip_id, linear_gain)`.
    pub outputs: Vec<(u32, f32)>,
}

struct FxInsertSlot {
    processor: Box<dyn AudioEffectProcessor>,
    dry_l: Vec<f32>,
    dry_r: Vec<f32>,
    wet_l: Vec<f32>,
    wet_r: Vec<f32>,
    dry_delay: pdc::DelayLine,
    latency: u32,
}

impl FxInsertSlot {
    fn new(mut spec: FxInsertSpec, initial_lat: u32, sample_rate: u32, delay_room: u32) -> Self {
        let _ = spec.processor.take_latency_changed();
        let mut dry_delay = pdc::DelayLine::new(initial_lat.max(delay_room) as usize, sample_rate);
        dry_delay.set_delay_immediate(initial_lat as usize);
        Self {
            processor: spec.processor,
            dry_l: vec![0.0; Mixer::LIVE_BLOCK_FRAMES],
            dry_r: vec![0.0; Mixer::LIVE_BLOCK_FRAMES],
            wet_l: vec![0.0; Mixer::LIVE_BLOCK_FRAMES],
            wet_r: vec![0.0; Mixer::LIVE_BLOCK_FRAMES],
            dry_delay,
            latency: initial_lat,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn process_block(&mut self, left: &mut [f32], right: &mut [f32], sample_rate: u32, is_playing: bool, position_ms: f64, speed: f64) -> bool {
        let frames = left.len().min(right.len()).min(self.dry_l.len());
        let bypassed = self.processor.is_bypassed();
        let wet_dry = {
            let w = self.processor.wet_dry();
            if w.is_finite() { w.clamp(0.0, 1.0) } else { 1.0 }
        };

        self.dry_l[..frames].copy_from_slice(&left[..frames]);
        self.dry_r[..frames].copy_from_slice(&right[..frames]);
        self.dry_delay.process_block(&mut self.dry_l[..frames], &mut self.dry_r[..frames]);

        if bypassed {
            self.wet_l[..frames].copy_from_slice(&left[..frames]);
            self.wet_r[..frames].copy_from_slice(&right[..frames]);
            self.processor.process_block(&mut self.wet_l[..frames], &mut self.wet_r[..frames], sample_rate, is_playing, position_ms, speed, true);
            left[..frames].copy_from_slice(&self.dry_l[..frames]);
            right[..frames].copy_from_slice(&self.dry_r[..frames]);
        } else {
            self.processor.process_block(&mut left[..frames], &mut right[..frames], sample_rate, is_playing, position_ms, speed, false);
            if (wet_dry - 1.0).abs() > 1e-6 {
                let dry_gain = 1.0 - wet_dry;
                for i in 0..frames {
                    let wl = sanitize_live_sample(left[i]);
                    let wr = sanitize_live_sample(right[i]);
                    left[i] = self.dry_l[i] * dry_gain + wl * wet_dry;
                    right[i] = self.dry_r[i] * dry_gain + wr * wet_dry;
                }
            } else {
                for i in 0..frames {
                    left[i] = sanitize_live_sample(left[i]);
                    right[i] = sanitize_live_sample(right[i]);
                }
            }
        }

        // Another graph with the same effect may have taken the message, so the delay itself decides.
        let _ = self.processor.take_latency_changed();
        let new_lat = self.processor.latency_samples();
        if new_lat == self.latency {
            return false;
        }
        self.latency = new_lat;
        self.dry_delay.set_delay_crossfade(new_lat as usize);
        true
    }
}

struct FxStripNode {
    id: u32,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    inserts: Vec<FxInsertSlot>,
    first_edge: usize,
    edge_count: usize,
}

struct FxEdge {
    to_idx: usize,
    gain: f32,
    delay: pdc::DelayLine,
}

/// Pre-allocated, lock-free multi-strip audio routing & PDC graph executed by [`Mixer::render`].
pub struct MixerFxGraph {
    sample_rate: u32,
    nodes: Vec<FxStripNode>,
    edges: Vec<FxEdge>,
    edge_pairs: Vec<(usize, usize)>,
    own_latencies: Vec<u32>,
    topo_order: Vec<usize>,
    in_degree_scratch: Vec<usize>,
    arrival_scratch: Vec<u32>,
    edge_delay_scratch: Vec<u32>,
    edge_tmp_l: Vec<f32>,
    edge_tmp_r: Vec<f32>,
    strip_lookup: Vec<(u32, usize)>,
    dry_idx: usize,
    song_idx: usize,
    master_idx: usize,
    total_latency: u32,
    delay_room: u32,
}

impl MixerFxGraph {
    /// Builds a validated, acyclic multi-strip FX graph with pre-allocated delay lines and
    /// scratch buffers so RT callbacks perform zero allocations (even on dynamic PDC changes).
    pub fn new(sample_rate: u32, strips: Vec<FxStripSpec>) -> Result<Self, String> {
        // Read once: an effect can change its delay while the graph is built.
        let latencies: Vec<Vec<u32>> = strips.iter().map(|strip| strip.inserts.iter().map(|ins| ins.processor.latency_samples()).collect()).collect();
        let pdc_nodes: Vec<pdc::PdcNode> = strips
            .iter()
            .zip(&latencies)
            .map(|(strip, latencies)| pdc::PdcNode {
                id: strip.id,
                own_latency: latencies.iter().fold(0u32, |acc, &latency| acc.saturating_add(latency)),
                outputs: strip.outputs.iter().map(|&(target, _)| target).collect(),
            })
            .collect();
        let plan = pdc::compute_pdc(&pdc_nodes)?;
        let delay_room = plan.total_latency.max(MAX_DYNAMIC_PDC_DELAY);

        let find_req = |id: u32, label: &str| -> Result<usize, String> {
            strips.iter().position(|strip| strip.id == id).ok_or_else(|| format!("MixerFxGraph requires {label} strip ({id})"))
        };
        let dry_idx = find_req(STRIP_DRY, "DRY")?;
        let song_idx = find_req(STRIP_SONG, "SONG")?;
        let _hitsounds_idx = find_req(STRIP_HITSOUNDS, "HITSOUNDS")?;
        let master_idx = find_req(STRIP_MASTER, "MASTER")?;

        let mut strip_lookup: Vec<(u32, usize)> = strips.iter().enumerate().map(|(idx, strip)| (strip.id, idx)).collect();
        strip_lookup.sort_unstable_by_key(|&(id, _)| id);

        let index_of = |id: u32| -> usize { strip_lookup.binary_search_by_key(&id, |&(key, _)| key).map_or(dry_idx, |pos| strip_lookup[pos].1) };

        let mut nodes = Vec::with_capacity(strips.len());
        let mut own_latencies = Vec::with_capacity(strips.len());
        let mut edges = Vec::new();
        let mut edge_pairs = Vec::new();

        for (strip, latencies) in strips.into_iter().zip(latencies) {
            let first_edge = edges.len();
            let edge_count = strip.outputs.len();
            for (target_id, gain) in strip.outputs {
                let to_idx = index_of(target_id);
                let delay_samples = plan.delay_for_edge(strip.id, target_id);
                let mut delay = pdc::DelayLine::new(delay_room as usize, sample_rate);
                delay.set_delay_immediate(delay_samples as usize);
                edges.push(FxEdge { to_idx, gain: if gain.is_finite() { gain } else { 1.0 }, delay });
                let from_idx = nodes.len();
                edge_pairs.push((from_idx, to_idx));
            }
            let mut own_lat = 0u32;
            let mut inserts = Vec::with_capacity(strip.inserts.len());
            for (ins, latency) in strip.inserts.into_iter().zip(latencies) {
                let slot = FxInsertSlot::new(ins, latency, sample_rate, delay_room);
                own_lat = own_lat.saturating_add(slot.latency);
                inserts.push(slot);
            }
            own_latencies.push(own_lat);
            nodes.push(FxStripNode {
                id: strip.id,
                buf_l: vec![0.0; Mixer::LIVE_BLOCK_FRAMES],
                buf_r: vec![0.0; Mixer::LIVE_BLOCK_FRAMES],
                inserts,
                first_edge,
                edge_count,
            });
        }

        let topo_order: Vec<usize> = plan.topo_order.iter().map(|&id| index_of(id)).collect();
        let node_count = nodes.len();
        let edge_count = edges.len();

        Ok(Self {
            sample_rate: sample_rate.max(1),
            nodes,
            edges,
            edge_pairs,
            own_latencies,
            topo_order,
            in_degree_scratch: vec![0; node_count],
            arrival_scratch: vec![0; node_count],
            edge_delay_scratch: vec![0; edge_count],
            edge_tmp_l: vec![0.0; Mixer::LIVE_BLOCK_FRAMES],
            edge_tmp_r: vec![0.0; Mixer::LIVE_BLOCK_FRAMES],
            strip_lookup,
            dry_idx,
            song_idx,
            master_idx,
            total_latency: plan.total_latency,
            delay_room,
        })
    }

    pub fn total_latency_samples(&self) -> u32 {
        self.total_latency
    }

    /// The longest delay of the whole graph that every strip can still make up for.
    pub fn delay_room(&self) -> u32 {
        self.delay_room
    }

    fn strip_index(&self, strip_id: u32) -> usize {
        if strip_id == STRIP_DRY {
            return self.dry_idx;
        }
        self.strip_lookup.binary_search_by_key(&strip_id, |&(id, _)| id).map_or(self.dry_idx, |pos| self.strip_lookup[pos].1)
    }

    pub(crate) fn clear_buffers(&mut self, frames: usize) {
        for node in &mut self.nodes {
            node.buf_l[..frames].fill(0.0);
            node.buf_r[..frames].fill(0.0);
        }
    }

    pub(crate) fn reset(&mut self) {
        for node in &mut self.nodes {
            node.buf_l.fill(0.0);
            node.buf_r.fill(0.0);
            for slot in &mut node.inserts {
                slot.dry_delay.reset();
                slot.processor.reset();
            }
        }
        for edge in &mut self.edges {
            edge.delay.reset();
        }
    }

    #[inline]
    pub(crate) fn add_song_frame(&mut self, frame_idx: usize, l: f32, r: f32) {
        let node = &mut self.nodes[self.song_idx];
        node.buf_l[frame_idx] += l;
        node.buf_r[frame_idx] += r;
    }

    #[inline]
    pub(crate) fn add_dry_frame(&mut self, frame_idx: usize, l: f32, r: f32) {
        let node = &mut self.nodes[self.dry_idx];
        node.buf_l[frame_idx] += l;
        node.buf_r[frame_idx] += r;
    }

    #[inline]
    pub(crate) fn add_strip_frame(&mut self, strip_id: u32, frame_idx: usize, l: f32, r: f32) {
        let idx = self.strip_index(strip_id);
        let node = &mut self.nodes[idx];
        node.buf_l[frame_idx] += l;
        node.buf_r[frame_idx] += r;
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn process_block(
        &mut self,
        frames: usize,
        is_playing: bool,
        position_ms: f64,
        speed: f64,
        hitsound_gain: f32,
        song_peak: &mut f32,
        hitsound_peak: &mut f32,
    ) {
        let mut any_latency_changed = false;
        let sample_rate = self.sample_rate;

        for topo_pos in 0..self.topo_order.len() {
            let u = self.topo_order[topo_pos];
            let (first_edge, edge_count, node_id) = {
                let node = &mut self.nodes[u];
                let mut strip_latency = 0u32;
                for slot in &mut node.inserts {
                    if slot.process_block(&mut node.buf_l[..frames], &mut node.buf_r[..frames], sample_rate, is_playing, position_ms, speed) {
                        any_latency_changed = true;
                    }
                    strip_latency = strip_latency.saturating_add(slot.latency);
                }
                self.own_latencies[u] = strip_latency;

                if node.id == STRIP_HITSOUNDS {
                    for i in 0..frames {
                        node.buf_l[i] *= hitsound_gain;
                        node.buf_r[i] *= hitsound_gain;
                        let p = node.buf_l[i].abs().max(node.buf_r[i].abs());
                        *hitsound_peak = hitsound_peak.max(p);
                    }
                } else if node.id == STRIP_SONG {
                    for i in 0..frames {
                        let p = node.buf_l[i].abs().max(node.buf_r[i].abs());
                        *song_peak = song_peak.max(p);
                    }
                }
                (node.first_edge, node.edge_count, node.id)
            };
            let _ = node_id;

            for edge_offset in 0..edge_count {
                let edge_idx = first_edge + edge_offset;
                self.edge_tmp_l[..frames].copy_from_slice(&self.nodes[u].buf_l[..frames]);
                self.edge_tmp_r[..frames].copy_from_slice(&self.nodes[u].buf_r[..frames]);
                let edge = &mut self.edges[edge_idx];
                edge.delay.process_block(&mut self.edge_tmp_l[..frames], &mut self.edge_tmp_r[..frames]);
                let gain = edge.gain;
                let to_idx = edge.to_idx;
                let target = &mut self.nodes[to_idx];
                for i in 0..frames {
                    target.buf_l[i] += self.edge_tmp_l[i] * gain;
                    target.buf_r[i] += self.edge_tmp_r[i] * gain;
                }
            }
        }

        if any_latency_changed
            && let Ok(new_total) = pdc::solve_dag_delays_in_place(
                &self.own_latencies,
                &self.edge_pairs,
                &mut self.edge_delay_scratch,
                &mut self.in_degree_scratch,
                &mut self.topo_order,
                &mut self.arrival_scratch,
            )
        {
            self.total_latency = new_total;
            for (edge_idx, &delay_samples) in self.edge_delay_scratch.iter().enumerate() {
                self.edges[edge_idx].delay.set_delay_crossfade(delay_samples as usize);
            }
        }
    }

    #[inline]
    pub(crate) fn master_channels(&self) -> (&[f32], &[f32]) {
        let master = &self.nodes[self.master_idx];
        (&master.buf_l, &master.buf_r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AudioClip, ScheduledSound};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    #[test]
    fn mixer_fx_graph_pdc_aligns_512_sample_insert_with_dry_cue_and_supports_bypass_wet_and_latency_change() {
        struct DelayedGainEffect {
            delay: pdc::DelayLine,
            latency: u32,
            pending_latency: Arc<AtomicU32>,
            latency_dirty: Arc<AtomicBool>,
            changed_notify: bool,
            bypassed: Arc<AtomicBool>,
            wet_bits: Arc<AtomicU32>,
            gain: f32,
        }

        impl AudioEffectProcessor for DelayedGainEffect {
            fn process_block(
                &mut self,
                left: &mut [f32],
                right: &mut [f32],
                _sample_rate: u32,
                _is_playing: bool,
                _position_ms: f64,
                _speed: f64,
                bypassed: bool,
            ) {
                if self.latency_dirty.swap(false, Ordering::AcqRel) {
                    let next = self.pending_latency.load(Ordering::Acquire);
                    if next != self.latency {
                        self.latency = next;
                        self.delay.set_delay_crossfade(next as usize);
                        self.changed_notify = true;
                    }
                }
                self.delay.process_block(left, right);
                if !bypassed {
                    for (l, r) in left.iter_mut().zip(right.iter_mut()) {
                        *l *= self.gain;
                        *r *= self.gain;
                    }
                }
            }

            fn latency_samples(&self) -> u32 {
                self.latency
            }

            fn wet_dry(&self) -> f32 {
                f32::from_bits(self.wet_bits.load(Ordering::Relaxed))
            }

            fn is_bypassed(&self) -> bool {
                self.bypassed.load(Ordering::Relaxed)
            }

            fn take_latency_changed(&mut self) -> bool {
                std::mem::take(&mut self.changed_notify)
            }

            fn reset(&mut self) {
                self.delay.reset();
            }
        }

        let sr = 48_000;
        let bypassed = Arc::new(AtomicBool::new(false));
        let wet_bits = Arc::new(AtomicU32::new(1.0_f32.to_bits()));
        let pending_latency = Arc::new(AtomicU32::new(512));
        let latency_dirty = Arc::new(AtomicBool::new(false));
        let mut init_dl = pdc::DelayLine::new(2048, sr);
        init_dl.set_delay_immediate(512);
        let fx = DelayedGainEffect {
            delay: init_dl,
            latency: 512,
            pending_latency: Arc::clone(&pending_latency),
            latency_dirty: Arc::clone(&latency_dirty),
            changed_notify: false,
            bypassed: Arc::clone(&bypassed),
            wet_bits: Arc::clone(&wet_bits),
            gain: 0.5,
        };

        let graph = MixerFxGraph::new(
            sr,
            vec![
                FxStripSpec { id: STRIP_DRY, inserts: vec![], outputs: vec![(STRIP_HITSOUNDS, 1.0)] },
                FxStripSpec { id: STRIP_LANE_BASE, inserts: vec![FxInsertSpec::new(Box::new(fx))], outputs: vec![(STRIP_HITSOUNDS, 1.0)] },
                FxStripSpec { id: STRIP_HITSOUNDS, inserts: vec![], outputs: vec![(STRIP_MASTER, 1.0)] },
                FxStripSpec { id: STRIP_SONG, inserts: vec![], outputs: vec![(STRIP_MASTER, 1.0)] },
                FxStripSpec { id: STRIP_MASTER, inserts: vec![], outputs: vec![] },
            ],
        )
        .unwrap();
        assert_eq!(graph.total_latency_samples(), 512);

        let mut impulse = vec![0.0_f32; 2048];
        impulse[0] = 0.4;
        let clip = Arc::new(AudioClip { samples: impulse, channels: 1, sample_rate: sr });

        let mut mixer = Mixer::new(sr);
        mixer.limiter_enabled = false;
        mixer.set_fx_graph(Some(Box::new(graph)));
        mixer.cues = vec![
            ScheduledSound { at_ms: 0.0, end_ms: None, clip: clip.clone(), gain: 1.0, strip_id: STRIP_DRY, shape: Default::default() },
            ScheduledSound { at_ms: 0.0, end_ms: None, clip: clip.clone(), gain: 1.0, strip_id: STRIP_LANE_BASE, shape: Default::default() },
        ];
        mixer.playing = true;
        let mut out = vec![0.0_f32; 1024 * 2];
        mixer.render(&mut out, 2);

        // Dry (0.4) + 0.5x wet (0.2) both arrive at exact sample 512 => 0.6!
        let peak_sample = (0..1024).find(|&i| out[i * 2] > 0.1).expect("aligned impulse at 512");
        assert_eq!(peak_sample, 512);
        assert!((out[512 * 2] - 0.6).abs() < 1e-5, "got {}", out[512 * 2]);

        // Soft bypass: keeps sample 512 alignment while restoring unity dry gain (0.4 + 0.4 = 0.8).
        bypassed.store(true, Ordering::Relaxed);
        mixer.seek(0.0);
        out.fill(0.0);
        mixer.render(&mut out, 2);
        assert!((out[512 * 2] - 0.8).abs() < 1e-5, "bypassed got {}", out[512 * 2]);

        // 50% wet/dry blend: 0.4 (dry cue) + (0.5*0.4 + 0.5*0.2) = 0.4 + 0.3 = 0.7 at sample 512.
        bypassed.store(false, Ordering::Relaxed);
        wet_bits.store(0.5_f32.to_bits(), Ordering::Relaxed);
        mixer.seek(0.0);
        out.fill(0.0);
        mixer.render(&mut out, 2);
        assert!((out[512 * 2] - 0.7).abs() < 1e-5, "wet50 got {}", out[512 * 2]);

        // Dynamic latency change 512 -> 256 crossfades without NaNs and settles at 256.
        wet_bits.store(1.0_f32.to_bits(), Ordering::Relaxed);
        pending_latency.store(256, Ordering::Release);
        latency_dirty.store(true, Ordering::Release);
        let mut warm = vec![0.0_f32; 1024 * 2];
        mixer.render(&mut warm, 2);
        assert!(warm.iter().all(|s| s.is_finite()));
        assert_eq!(mixer.pdc_latency_samples(), 256);

        mixer.seek(0.0);
        out.fill(0.0);
        mixer.render(&mut out, 2);
        assert!((out[256 * 2] - 0.6).abs() < 1e-5, "relocated got {}", out[256 * 2]);
    }

    #[test]
    fn a_waiting_graph_drops_a_delay_that_ended_before_its_first_block() {
        struct SharedDelay {
            latency: Arc<AtomicU32>,
            changed: Arc<AtomicBool>,
        }
        impl AudioEffectProcessor for SharedDelay {
            fn process_block(&mut self, _: &mut [f32], _: &mut [f32], _: u32, _: bool, _: f64, _: f64, _: bool) {
                if self.latency.swap(0, Ordering::AcqRel) != 0 {
                    self.changed.store(true, Ordering::Release);
                }
            }
            fn latency_samples(&self) -> u32 {
                self.latency.load(Ordering::Acquire)
            }
            fn take_latency_changed(&mut self) -> bool {
                self.changed.swap(false, Ordering::AcqRel)
            }
        }
        let (latency, changed) = (Arc::new(AtomicU32::new(12_288)), Arc::new(AtomicBool::new(false)));
        let graph = || {
            let effect = SharedDelay { latency: latency.clone(), changed: changed.clone() };
            let strips = vec![
                FxStripSpec { id: STRIP_DRY, inserts: vec![], outputs: vec![(STRIP_HITSOUNDS, 1.0)] },
                FxStripSpec { id: STRIP_HITSOUNDS, inserts: vec![], outputs: vec![(STRIP_MASTER, 1.0)] },
                FxStripSpec { id: STRIP_SONG, inserts: vec![FxInsertSpec::new(Box::new(effect))], outputs: vec![(STRIP_MASTER, 1.0)] },
                FxStripSpec { id: STRIP_MASTER, inserts: vec![], outputs: vec![] },
            ];
            MixerFxGraph::new(48_000, strips).unwrap()
        };
        let (mut old, mut new) = (graph(), graph());
        assert_eq!((old.total_latency_samples(), new.total_latency_samples()), (12_288, 12_288));

        old.process_block(64, true, 0.0, 1.0, 1.0, &mut 0.0, &mut 0.0);
        assert_eq!(old.total_latency_samples(), 0);
        new.process_block(64, true, 0.0, 1.0, 1.0, &mut 0.0, &mut 0.0);
        assert_eq!(new.total_latency_samples(), 0, "the hits are on time after the change of graph");
    }

    /// Do you hear the drums twice after the effect gets its longer delay at 2.0 s?
    #[test]
    #[ignore = "listening test: makes sound files, checks nothing"]
    fn listen_longer_fx_delay() {
        use crate::RtBenchHarness;
        use std::io::Write;

        const RATE: usize = 32_000; // Exactly 125 callbacks to the change.
        const LONG: usize = 12_288;
        struct SongDelay {
            line: pdc::DelayLine,
            latency: usize,
            changed: bool,
        }
        impl AudioEffectProcessor for SongDelay {
            fn process_block(&mut self, left: &mut [f32], right: &mut [f32], _: u32, _: bool, position_ms: f64, _: f64, _: bool) {
                if self.latency == 0 && position_ms >= 2000.0 {
                    self.latency = LONG;
                    self.line.reset();
                    self.line.set_delay_immediate(LONG);
                    self.changed = true;
                }
                self.line.process_block(left, right);
            }
            fn latency_samples(&self) -> u32 {
                self.latency as u32
            }
            fn take_latency_changed(&mut self) -> bool {
                std::mem::take(&mut self.changed)
            }
        }
        let graph = |latency| {
            let mut line = pdc::DelayLine::new(LONG, RATE as u32);
            line.set_delay_immediate(latency);
            let effect = SongDelay { line, latency, changed: false };
            let insert = FxInsertSpec::new(Box::new(effect));
            let strips = vec![
                FxStripSpec { id: STRIP_DRY, inserts: vec![], outputs: vec![(STRIP_HITSOUNDS, 1.0)] },
                FxStripSpec { id: STRIP_HITSOUNDS, inserts: vec![], outputs: vec![(STRIP_MASTER, 1.0)] },
                FxStripSpec { id: STRIP_SONG, inserts: vec![insert], outputs: vec![(STRIP_MASTER, 1.0)] },
                FxStripSpec { id: STRIP_MASTER, inserts: vec![], outputs: vec![] },
            ];
            Some(Box::new(MixerFxGraph::new(RATE as u32, strips).unwrap()))
        };
        let dir = std::path::PathBuf::from(std::env::var_os("DAWSU_LISTEN").unwrap()).join("delay");
        std::fs::create_dir_all(&dir).unwrap();
        let mono = |samples| Arc::new(AudioClip { samples, channels: 1, sample_rate: RATE as u32 });
        let drum = mono(
            (0..RATE / 10)
                .map(|i| {
                    let t = i as f32 / RATE as f32;
                    0.34 * (-55.0 * t).exp() * (std::f32::consts::TAU * (210.0 - 750.0 * t) * t).sin()
                })
                .collect(),
        );
        let mut song = vec![0.0; RATE * 8];
        let mut cues = Vec::new();
        for beat in 0..15 {
            let start = RATE / 4 + beat * RATE / 2;
            song[start..start + drum.samples.len()].copy_from_slice(&drum.samples);
            cues.push(ScheduledSound {
                at_ms: (250 + beat * 500) as f64,
                end_ms: None,
                clip: drum.clone(),
                gain: 1.0,
                strip_id: STRIP_DRY,
                shape: Default::default(),
            });
        }
        let song = mono(song);
        let mut reference = Vec::new();
        for name in ["reference", "new", "broken"] {
            let mut engine = RtBenchHarness::new(RATE as u32, 2);
            let load = engine.prepare_load(Some(song.clone()), cues.clone(), 1.0);
            engine.push_prepared_load(load);
            engine.gains(1.0, 1.0);
            engine.set_fx_graph(graph(if name == "reference" { LONG } else { 0 }));
            engine.play(true);
            let mut out = vec![0.0; RATE * 8 * 2];
            for (block, buf) in out.as_chunks_mut::<{ 512 * 2 }>().0.iter_mut().enumerate() {
                // Stand in for the application's poll and swap. The broken graph stays in use.
                if block * 512 == 2 * RATE && name == "new" {
                    engine.set_fx_graph(graph(LONG));
                }
                engine.fill(buf);
            }
            if name == "reference" {
                reference = out.clone();
            } else if name == "broken" {
                // The cue at 3.25 s arrives 4096 frames before its matching drum.
                let early = (3 * RATE + RATE / 4 + 8192) * 2;
                assert!(reference[early + 8192..early + 8192 + 640].iter().any(|s| s.abs() > 0.1));
                assert!((early..early + 640).any(|i| out[i].abs() > 0.1 && reference[i].abs() < 0.001));
            }
            let size = (out.len() * 2) as u32;
            let mut wav = b"RIFF".to_vec();
            wav.extend((36 + size).to_le_bytes());
            wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
            wav.extend((RATE as u32).to_le_bytes());
            wav.extend((RATE as u32 * 4).to_le_bytes());
            wav.extend(b"\x04\0\x10\0data");
            wav.extend(size.to_le_bytes());
            wav.extend(out.iter().flat_map(|s| ((s * 32767.0) as i16).to_le_bytes()));
            std::fs::File::create_new(dir.join(format!("{name}.wav"))).unwrap().write_all(&wav).unwrap();
        }
    }
}
