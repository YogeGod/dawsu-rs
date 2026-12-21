//! Test-only frame spans for the perf benchmarks (`smoke_tests::perf_hit_edits`). `probe!("name")`
//! times the rest of the enclosing block; in non-test builds it expands to nothing.

#[cfg(test)]
use std::cell::RefCell;
#[cfg(test)]
use std::time::{Duration, Instant};

#[cfg(test)]
thread_local! {
    static TOTALS: RefCell<Vec<(&'static str, Duration, Duration, u32)>> = const { RefCell::new(Vec::new()) };
}

#[cfg(test)]
pub(crate) struct Span(&'static str, Instant);

#[cfg(test)]
impl Span {
    pub(crate) fn new(name: &'static str) -> Self {
        Span(name, Instant::now())
    }
}

#[cfg(test)]
impl Drop for Span {
    fn drop(&mut self) {
        let took = self.1.elapsed();
        if took >= Duration::from_millis(16) && std::env::var_os("DAWSU_TRIAL").is_some() {
            eprintln!("slow span {} {:.2} ms", self.0, took.as_secs_f64() * 1000.);
        }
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

#[cfg(test)]
/// Takes the totals so far: (name, total, max, count).
pub(crate) fn take() -> Vec<(&'static str, Duration, Duration, u32)> {
    TOTALS.with(|t| std::mem::take(&mut *t.borrow_mut()))
}

macro_rules! probe {
    ($name:literal) => {
        #[cfg(test)]
        let _probe = crate::perf_probe::Span::new($name);
    };
    ($var:ident = $name:literal) => {
        #[cfg(test)]
        let $var = crate::perf_probe::Span::new($name);
    };
}

/// Ends a span started with `probe!(var = "name")`.
macro_rules! probe_end {
    ($var:ident) => {
        #[cfg(test)]
        drop($var);
    };
}
#[allow(unused_imports)]
pub(crate) use {probe, probe_end};
