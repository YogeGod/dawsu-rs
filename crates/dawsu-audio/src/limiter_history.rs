//! One requested lap. The callback owns the producer and never reads the consumer lock.
use crate::{SpscConsumer, SpscProducer, spsc_ring};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU32, AtomicU64, Ordering},
};

const CAP: usize = 256;
const BINS: usize = 512;
const DONE: u64 = 1;
const LOST: u64 = 2;

#[derive(Clone, Copy, Debug)]
pub struct LimiterDip {
    pub ms: f64,
    pub gain: f32,
    pub lap: u64,
    pub generation: u64,
}

pub(crate) struct History {
    next: AtomicU64,
    state: AtomicU64,
    rx: Mutex<SpscConsumer<LimiterDip, CAP>>,
    trace: [AtomicU32; BINS],
}

pub struct LimiterPass {
    history: Arc<History>,
    id: u64,
    dips: Vec<LimiterDip>,
}
impl History {
    pub(crate) fn request(self: &Arc<Self>) -> LimiterPass {
        let id = self.next.fetch_add(4, Ordering::Relaxed) + 4;
        let mut rx = self.rx.lock().unwrap();
        while rx.try_pop().is_some() {}
        LimiterPass { history: self.clone(), id, dips: Vec::new() }
    }
}
impl LimiterPass {
    pub(crate) fn id(&self) -> u64 {
        self.id
    }
    /// Minimum applied gain in each equal interval of the measured loop.
    pub fn gain_trace(&self) -> Option<[f32; BINS]> {
        let h = &self.history;
        if h.state.load(Ordering::Acquire) != self.id + DONE {
            return None;
        }
        let trace = std::array::from_fn(|i| f32::from_bits(h.trace[i].load(Ordering::Relaxed)));
        (h.next.load(Ordering::Acquire) == self.id).then_some(trace)
    }
    /// A pass is never ranked before its closing wrap, or after a dropped observation.
    pub fn ranked(&mut self) -> Result<Option<&[LimiterDip]>, &'static str> {
        let h = &self.history;
        let state = h.state.load(Ordering::Acquire);
        if h.next.load(Ordering::Acquire) != self.id || state > self.id + DONE {
            return Err("Incomplete or changed mix. Measure again.");
        }
        if state != self.id + DONE {
            return Ok(None);
        }
        if self.dips.is_empty() {
            let mut rx = h.rx.lock().unwrap();
            if h.next.load(Ordering::Acquire) != self.id {
                return Err("Another pass started.");
            }
            while let Some(d) = rx.try_pop() {
                if d.generation == self.id {
                    self.dips.push(d)
                }
            }
            self.dips.sort_by(|a, b| a.gain.total_cmp(&b.gain));
        }
        Ok(Some(&self.dips))
    }
}

pub(crate) struct Observer {
    pub history: Arc<History>,
    tx: SpscProducer<LimiterDip, CAP>,
    id: u64,
    lap: u64,
    active: bool,
    waiting: bool,
    peak: Option<LimiterDip>,
    recovered: u32,
    gap: u32,
    left: f64,
    bins_per_ms: f64,
}
impl Observer {
    pub fn new(rate: u32) -> Self {
        let (tx, rx) = spsc_ring();
        Self {
            history: Arc::new(History {
                next: AtomicU64::new(0),
                state: AtomicU64::new(0),
                trace: std::array::from_fn(|_| AtomicU32::new(1f32.to_bits())),
                rx: Mutex::new(rx),
            }),
            tx,
            id: 0,
            lap: 0,
            active: false,
            waiting: false,
            peak: None,
            recovered: 0,
            gap: (rate / 100).max(1),
            left: 0.,
            bins_per_ms: 0.,
        }
    }
    pub fn set_range(&mut self, left: f64, right: f64) {
        self.left = left;
        self.bins_per_ms = BINS as f64 / (right - left);
        for bin in &self.history.trace {
            bin.store(1f32.to_bits(), Ordering::Relaxed);
        }
    }
    pub fn arm(&mut self, id: u64, lap: u64, valid: bool) {
        self.id = id;
        self.lap = lap;
        self.active = valid;
        self.waiting = false;
        self.peak = None;
        self.recovered = 0;
        self.history.state.store(if valid { id } else { id + LOST }, Ordering::Release);
    }
    // A hardware buffer can run between the seek and the arm command.
    // In that case wait for L instead of presenting a partial first lap.
    pub fn wait_for_left(&mut self) {
        self.waiting = self.active;
        self.active = false;
    }
    // Navigation breaks lap continuity without changing the mix of a finished lap.
    pub fn interrupt(&mut self) {
        if self.active || self.waiting {
            self.invalidate();
        }
    }
    pub fn invalidate(&mut self) {
        self.waiting = false;
        if self.id != 0 {
            self.active = false;
            self.history.state.store(self.id + LOST, Ordering::Release);
        }
    }
    fn emit(&mut self) {
        if let Some(d) = self.peak.take()
            && self.tx.try_push(d).is_err()
        {
            self.invalidate();
        }
    }
    pub fn wrap(&mut self) {
        if self.waiting {
            self.waiting = false;
            self.active = true;
            self.lap = self.lap.wrapping_add(1);
            return;
        }
        if self.active {
            self.emit();
            if self.active {
                self.history.state.store(self.id + DONE, Ordering::Release);
            }
            self.active = false;
        }
    }
    #[inline]
    pub fn observe(&mut self, ms: f64, gain: f32) {
        if !self.active {
            return;
        }
        // One callback writer. The UI only reads a finished generation.
        let bin = &self.history.trace[(((ms - self.left) * self.bins_per_ms) as usize).min(BINS - 1)];
        if gain < f32::from_bits(bin.load(Ordering::Relaxed)) {
            bin.store(gain.to_bits(), Ordering::Relaxed);
        }
        // Start at about 0.1 dB, finish after 10 ms continuously below 0.02 dB reduction.
        if let Some(peak) = &mut self.peak {
            if gain < peak.gain {
                peak.gain = gain;
                peak.ms = ms;
            }
            if gain >= 0.9977 {
                self.recovered += 1;
                if self.recovered >= self.gap {
                    self.emit();
                }
            } else {
                self.recovered = 0;
            }
        } else if gain < 0.98855 {
            self.peak = Some(LimiterDip { ms, gain, lap: self.lap, generation: self.id });
            self.recovered = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mapper_27_partial_first_lap_is_excluded_and_disabled_limiter_is_unavailable() {
        let mut m = crate::Mixer::new(48000);
        m.playing = true;
        m.cycle = Some((0., 10.));
        m.position_ms = 5.;
        let mut pass = m.observer.history.request();
        m.arm_limiter(pass.id());
        m.render(&mut [0.; 512], 2);
        assert!(pass.ranked().unwrap().is_none());
        m.render(&mut [0.; 1024], 2);
        assert!(pass.ranked().unwrap().unwrap().is_empty());
        m.limiter_enabled = false;
        let mut pass = m.observer.history.request();
        m.arm_limiter(pass.id());
        assert!(pass.ranked().is_err());
    }

    #[test]
    fn mapper_27_quiet_interrupted_sustained_and_overflow() {
        let mut o = Observer::new(1000);
        let mut pass = o.history.request();
        o.arm(pass.id(), 0, true);
        o.observe(0., 0.999);
        o.wrap();
        assert!(pass.ranked().unwrap().unwrap().is_empty());
        let mut pass = o.history.request();
        o.arm(pass.id(), 1, true);
        o.observe(0., 0.8);
        for i in 1..10 {
            o.observe(i as f64, 1.);
        }
        o.observe(10., 0.6);
        o.wrap();
        assert_eq!(pass.ranked().unwrap().unwrap().len(), 1);
        let mut pass = o.history.request();
        o.arm(pass.id(), 2, true);
        o.invalidate();
        assert!(pass.ranked().is_err());
        let mut pass = o.history.request();
        o.arm(pass.id(), 3, true);
        for i in 0..=CAP {
            o.observe(i as f64, 0.5);
            for _ in 0..10 {
                o.observe(0., 1.);
            }
        }
        o.wrap();
        assert!(pass.ranked().is_err());
    }
}
