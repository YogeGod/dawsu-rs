//! A picture source for tests: no GPU, pictures made on the spot or held back.
use super::*;
use std::sync::Mutex;

#[derive(Default)]
pub(crate) struct Log {
    /// The egui pass of each real request.
    pub(crate) passes: Vec<u64>,
    pub(crate) warm_ups: usize,
    /// A weak reference lets tests observe when the worker releases the latest picture.
    pub(crate) last_frame: std::sync::Weak<ColorImage>,
    /// Requests not answered yet (`auto` off).
    pub(crate) held: Vec<Deliver>,
}

pub(crate) struct FakeFrames {
    pub(crate) log: Arc<Mutex<Log>>,
    /// Answer each request at once with a picture of the whole window.
    pub(crate) auto: bool,
}

impl FakeFrames {
    pub(crate) fn new(auto: bool) -> (FakeFrames, Arc<Mutex<Log>>) {
        let log = Arc::new(Mutex::new(Log::default()));
        (FakeFrames { log: Arc::clone(&log), auto }, log)
    }
}

/// A grey picture the size of `ctx`'s window in pixels.
pub(crate) fn window_picture(ctx: &egui::Context) -> Arc<ColorImage> {
    let (screen, ppp) = window(ctx);
    let size = [(screen.width() * ppp).round() as usize, (screen.height() * ppp).round() as usize];
    Arc::new(ColorImage::filled(size, egui::Color32::from_rgb(40, 80, 120)))
}

impl FrameSource for FakeFrames {
    fn request(&mut self, ctx: &egui::Context, deliver: Deliver) {
        let mut log = self.log.lock().unwrap();
        if deliver.is_warm_up() {
            log.warm_ups += 1;
            return;
        }
        log.passes.push(ctx.cumulative_pass_nr());
        if self.auto {
            let picture = window_picture(ctx);
            log.last_frame = Arc::downgrade(&picture);
            drop(log);
            deliver.deliver(picture);
        } else {
            log.held.push(deliver);
        }
    }
}
