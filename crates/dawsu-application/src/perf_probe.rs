//! TEMPORARY diagnosis spans (perf/hit-placement); removed before handoff.
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub static ENABLED: AtomicBool = AtomicBool::new(false);

thread_local! {
    static TOTALS: RefCell<Vec<(&'static str, Duration, Duration, u32)>> = const { RefCell::new(Vec::new()) };
}

pub struct Span(&'static str, Option<Instant>);

impl Span {
    pub fn new(name: &'static str) -> Self {
        Span(name, ENABLED.load(Ordering::Relaxed).then(Instant::now))
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        let Some(start) = self.1 else { return };
        let took = start.elapsed();
        TOTALS.with(|t| {
            let mut t = t.borrow_mut();
            match t.iter_mut().find(|e| e.0 == self.0) {
                Some(e) => {
                    e.1 += took;
                    e.2 = e.2.max(took);
                    e.3 += 1;
                }
                None => t.push((self.0, took, took, 1)),
            }
        });
    }
}

pub fn take() -> Vec<(&'static str, Duration, Duration, u32)> {
    TOTALS.with(|t| std::mem::take(&mut *t.borrow_mut()))
}
