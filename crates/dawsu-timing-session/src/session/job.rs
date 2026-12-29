use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU32, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};

#[derive(Default)]
pub(super) struct Signal {
    stop: AtomicBool,
    fraction: AtomicU32,
}
impl Signal {
    pub(super) fn stop(&self) -> &AtomicBool {
        &self.stop
    }
    pub fn cancelled(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
    pub fn progress(&self, p: f32) {
        self.fraction.store(p.clamp(0., 1.).to_bits(), Ordering::Relaxed)
    }
}

pub(super) struct Job<T> {
    signal: Arc<Signal>,
    rx: Receiver<Result<T, String>>,
}

impl<T: Send + 'static> Job<T> {
    pub fn start(f: impl FnOnce(&Signal) -> Result<T, String> + Send + 'static) -> Self {
        let signal = Arc::new(Signal::default());
        let worker = signal.clone();
        let (tx, rx) = mpsc::channel();
        // A panic or spawn failure disconnects the channel. The owner takes the
        // job out of its slot on either result, including a disconnected sender.
        let _ = std::thread::Builder::new().name("timing".into()).spawn(move || {
            let result = f(&worker);
            if !worker.cancelled() {
                let _ = tx.send(result);
            }
        });
        Self { signal, rx }
    }
    pub fn cancel(&self) {
        self.signal.stop.store(true, Ordering::Relaxed)
    }
    pub fn cancelled(&self) -> bool {
        self.signal.cancelled()
    }
    pub fn fraction(&self) -> f32 {
        f32::from_bits(self.signal.fraction.load(Ordering::Relaxed))
    }
    pub fn take(slot: &mut Option<Self>, wait: bool) -> Option<Result<T, String>> {
        let job = slot.as_ref()?;
        let result = if wait {
            job.rx.recv().ok()
        } else {
            match job.rx.try_recv() {
                Ok(v) => Some(v),
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => None,
            }
        };
        let cancelled = slot.take()?.cancelled();
        if cancelled {
            return None;
        }
        Some(result.unwrap_or_else(|| Err("A timing worker stopped unexpectedly.".into())))
    }
}
impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.signal.stop.store(true, Ordering::Relaxed)
    }
}
