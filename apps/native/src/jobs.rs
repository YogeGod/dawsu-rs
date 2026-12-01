//! Long jobs off the UI thread (docs/plans/2026-11-30-native-editor-thread.md): the app is shared
//! as `Arc<Mutex<…>>`, a job runs on its own thread holding the lock for the whole job, and while
//! it runs the UI draws the busy screen instead of touching the app. The busy slot is set before
//! the thread starts, so the UI never races the job for the lock (`std::sync::Mutex` is not fair).

use dawsu_application::bounce_plan::BounceCancelToken;
use eframe::egui;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError, mpsc};

/// The job running now: its name, and the token Cancel sets when it is a render.
#[derive(Clone)]
pub struct Busy {
    pub name: String,
    pub cancel: Option<BounceCancelToken>,
}

/// Where the running job is named; set from `spawn` until the job has let the lock go.
#[derive(Clone, Default)]
pub struct BusySlot(Arc<Mutex<Option<Busy>>>);

impl BusySlot {
    pub fn get(&self) -> Option<Busy> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    #[cfg_attr(not(test), expect(dead_code, reason = "the jobs move behind spawn in task 3 of the plan"))]
    fn set(&self, busy: Option<Busy>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = busy;
    }
}

/// A job's answer, once it has one. A job that panicked answers with the panic's message.
#[cfg_attr(not(test), expect(dead_code, reason = "the jobs move behind spawn in task 3 of the plan"))]
pub struct Pending<T> {
    rx: mpsc::Receiver<Result<T, String>>,
}

#[cfg_attr(not(test), expect(dead_code, reason = "the jobs move behind spawn in task 3 of the plan"))]
impl<T> Pending<T> {
    pub fn poll(&self) -> Option<Result<T, String>> {
        self.rx.try_recv().ok()
    }
}

/// Runs `work` on its own thread with the shared value locked for the whole job. The slot names
/// the job until the lock is free again.
#[cfg_attr(not(test), expect(dead_code, reason = "the jobs move behind spawn in task 3 of the plan"))]
pub fn spawn<A: Send + 'static, T: Send + 'static>(shared: &Arc<Mutex<A>>, busy: &BusySlot, name: &str, cancel: Option<BounceCancelToken>, work: impl FnOnce(&mut A) -> T + Send + 'static) -> Pending<T> {
    busy.set(Some(Busy { name: name.to_string(), cancel }));
    let (tx, rx) = mpsc::channel();
    let (shared, slot) = (shared.clone(), busy.clone());
    std::thread::spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&mut lock(&shared))));
        // A job that panicked leaves the lock poisoned; the app is still whole enough to go on, as
        // Tauri's `guard` turns a fault into an error.
        shared.clear_poison();
        slot.set(None);
        let _ = tx.send(result.map_err(|panic| panic.downcast_ref::<String>().cloned().or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "The job stopped unexpectedly.".into())));
    });
    Pending { rx }
}

/// The lock, poisoned or not.
#[cfg_attr(not(test), expect(dead_code, reason = "the jobs move behind spawn in task 3 of the plan"))]
pub fn lock<A>(shared: &Mutex<A>) -> MutexGuard<'_, A> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The lock when it is free (poisoned or not), none while a job holds it.
pub fn try_lock<A>(shared: &Mutex<A>) -> Option<MutexGuard<'_, A>> {
    match shared.try_lock() {
        Ok(guard) => Some(guard),
        Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

/// The busy screen: what runs, a spinner, and Cancel for a render. A close waits for the job, as
/// Tauri answers "Wait for the current job to finish.".
pub fn busy_screen(ui: &mut egui::Ui, busy: Option<&Busy>) {
    let ctx = ui.ctx().clone();
    if ctx.input(|i| i.viewport().close_requested()) {
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
    }
    let p = crate::theme::palette();
    egui::CentralPanel::default().frame(egui::Frame::new().fill(p.canvas)).show(ui, |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() / 2.0 - 60.0);
            ui.add(egui::Spinner::new().size(28.0));
            ui.add_space(12.0);
            ui.label(egui::RichText::new(busy.map_or("Working…", |b| b.name.as_str())).size(16.0).color(p.text));
            ui.label(egui::RichText::new("Wait for the current job to finish.").color(p.secondary));
            if let Some(token) = busy.and_then(|b| b.cancel.as_ref()) {
                ui.add_space(12.0);
                if token.is_cancelled() {
                    ui.label(egui::RichText::new("Cancelling…").color(p.muted));
                } else if ui.button("Cancel").clicked() {
                    token.cancel();
                }
            }
        });
    });
    ctx.request_repaint_after(std::time::Duration::from_millis(50));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn wait<T>(pending: &Pending<T>) -> Result<T, String> {
        let start = Instant::now();
        loop {
            if let Some(answer) = pending.poll() {
                return answer;
            }
            assert!(start.elapsed() < Duration::from_secs(5), "the job never answered");
            std::thread::yield_now();
        }
    }

    /// A job holds the lock while it runs and names itself in the slot; its answer comes through
    /// `poll`; afterwards the slot is clear and the lock free.
    #[test]
    fn a_job_holds_the_lock_and_answers() {
        let shared = Arc::new(Mutex::new(1u32));
        let slot = BusySlot::default();
        let (go, hold) = mpsc::channel::<()>();
        let pending = spawn(&shared, &slot, "Rendering", None, move |n| {
            hold.recv().ok();
            *n += 1;
            *n
        });
        assert_eq!(slot.get().map(|b| b.name), Some("Rendering".to_string()));
        // The job is waiting with the lock held (spin until its thread has taken it).
        let start = Instant::now();
        while shared.try_lock().is_ok() {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::yield_now();
        }
        assert!(try_lock(&shared).is_none());
        go.send(()).expect("job alive");
        assert_eq!(wait(&pending), Ok(2));
        assert!(slot.get().is_none());
        assert_eq!(*try_lock(&shared).expect("free"), 2);
    }

    /// A job that panics answers with an error and leaves the lock usable.
    #[test]
    fn a_panicking_job_leaves_an_error_and_the_lock() {
        let shared = Arc::new(Mutex::new(5u32));
        let slot = BusySlot::default();
        let pending = spawn(&shared, &slot, "Loading", None, |n: &mut u32| -> u32 {
            *n = 6;
            panic!("plug-in crashed");
        });
        assert_eq!(wait(&pending), Err("plug-in crashed".to_string()));
        assert!(slot.get().is_none());
        assert!(!shared.is_poisoned());
        assert_eq!(*lock(&shared), 6);
    }

    /// Cancel on the busy screen reaches the job through its token.
    #[test]
    fn cancel_reaches_the_job() {
        let shared = Arc::new(Mutex::new(()));
        let slot = BusySlot::default();
        let token = BounceCancelToken::new();
        let job_token = token.clone();
        let pending = spawn(&shared, &slot, "Rendering", Some(token), move |_| {
            let start = Instant::now();
            while !job_token.is_cancelled() {
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::yield_now();
            }
            "cancelled"
        });
        slot.get().and_then(|b| b.cancel).expect("a render has a token").cancel();
        assert_eq!(wait(&pending), Ok("cancelled"));
    }
}
