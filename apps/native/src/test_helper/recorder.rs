//! "Record a bug" on the egui side. The user drags a box first, then presses Record; only that box is
//! recorded, for the next 5 s. There is no always-on buffer.
//!
//! The egui thread only asks for pictures and hands them on: each screenshot callback does one
//! `try_send` into a `sync_channel(4)` and counts a picture that finds no room as dropped. The
//! worker crops and encodes (`dawsu_test_helper::recording`). Pictures come from a
//! [`FrameSource`]; tests put in a fake one, because kittest answers a real screenshot request by
//! starting a GPU renderer.
//!
//! Order of one recording: Record (that pass still draws the panel) -> the next pass draws the
//! collapsed mascot away from the box and asks for picture 0 -> one picture every 250 ms of egui
//! time until 5 s, 20 pictures or a stop -> the worker says how many it kept -> Save or Discard.

#[cfg(feature = "test-helper")]
use super::box_tool::BoxTool;
#[cfg(feature = "test-helper")]
use dawsu_test_helper::bug::AppState;
#[cfg(feature = "test-helper")]
use dawsu_test_helper::protocol::Rect as WireRect;
#[cfg(feature = "test-helper")]
use dawsu_test_helper::recording::{EndReason, MAX_FRAMES, RECORD_MS, SHOT_EVERY_MS, TOO_LARGE, window_too_large};
#[cfg(all(test, not(feature = "test-helper")))]
use eframe::egui::Rect;
#[cfg(not(feature = "test-helper"))]
use eframe::egui::{self, ColorImage};
#[cfg(feature = "test-helper")]
use eframe::egui::{self, ColorImage, Event, Key, Modifiers, RawInput, Rect, vec2};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
#[cfg(not(feature = "test-helper"))]
use std::sync::mpsc::SyncSender;
#[cfg(feature = "test-helper")]
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
#[cfg(feature = "test-helper")]
use std::time::Duration;

#[cfg(feature = "test-helper")]
pub(crate) const RECORD_LABEL: &str = "Record a bug";
#[cfg(feature = "test-helper")]
pub(crate) const RECORD_NOW_LABEL: &str = "Record";
#[cfg(feature = "test-helper")]
pub(crate) const REDRAG_LABEL: &str = "Drag again";
#[cfg(feature = "test-helper")]
pub(crate) const CANCEL_LABEL: &str = "Cancel";
#[cfg(feature = "test-helper")]
pub(crate) const STOP_LABEL: &str = "Stop recording";
#[cfg(feature = "test-helper")]
pub(crate) const SAVE_LABEL: &str = "Save bug";
#[cfg(feature = "test-helper")]
pub(crate) const DISCARD_LABEL: &str = "Discard";
#[cfg(feature = "test-helper")]
pub(crate) const NOTE_LABEL: &str = "What went wrong";
#[cfg(feature = "test-helper")]
pub(crate) const BOX_HINT: &str = "Drag a box over the bug. Esc cancels.";
#[cfg(feature = "test-helper")]
pub(crate) const READY_HINT: &str = "Press Record (or Enter), then make the bug happen.";
/// Pictures that may wait for the worker (plan 3.5): at most 4 whole windows in memory.
#[cfg(feature = "test-helper")]
pub(crate) const CHANNEL_SLOTS: usize = 4;
/// The outline is drawn this far outside the box, so it is never in a picture of the box.
#[cfg(feature = "test-helper")]
pub(crate) const OUTLINE_GAP: f32 = 2.0;
#[cfg(feature = "test-helper")]
pub(crate) const OUTLINE_WIDTH: f32 = 2.0;
/// The collapsed mascot with its red dot and countdown.
#[cfg(feature = "test-helper")]
pub(crate) const COLLAPSED_SIZE: egui::Vec2 = vec2(56.0, 64.0);
#[cfg(feature = "test-helper")]
const CORNER_MARGIN: f32 = 12.0;

/// One picture of the whole window, with the points-to-pixels factor at request time.
pub(crate) struct Shot {
    pub(crate) image: Arc<ColorImage>,
    #[cfg_attr(not(feature = "test-helper"), allow(dead_code))]
    pub(crate) pixels_per_point: f32,
}

/// One recording's counts, shared with its screenshot callbacks.
#[derive(Debug, Default)]
pub(crate) struct Counters {
    /// Callbacks that ran (pictures kept or dropped).
    pub(crate) delivered: AtomicU32,
    /// Pictures that found the channel full (or the worker gone).
    pub(crate) dropped: AtomicU32,
}

/// Hands one picture to the worker; never blocks. A warm-up shot has no channel.
pub(crate) struct Deliver {
    tx: Option<SyncSender<Shot>>,
    pixels_per_point: f32,
    counters: Arc<Counters>,
}

impl Deliver {
    pub(crate) fn deliver(self, image: Arc<ColorImage>) {
        if let Some(tx) = self.tx
            && tx.try_send(Shot { image, pixels_per_point: self.pixels_per_point }).is_err()
        {
            self.counters.dropped.fetch_add(1, Ordering::SeqCst);
        }
        // After `dropped`: a caller that sees every picture delivered sees the final drop count.
        self.counters.delivered.fetch_add(1, Ordering::SeqCst);
    }

    /// One picture into `tx`, for a UI idea's box (S6).
    pub(crate) fn single(tx: SyncSender<Shot>, pixels_per_point: f32) -> Deliver {
        Deliver { tx: Some(tx), pixels_per_point, counters: Arc::default() }
    }

    /// The warm-up shot (S0): taken once and thrown away.
    #[cfg(test)]
    pub(crate) fn is_warm_up(&self) -> bool {
        self.tx.is_none()
    }
}

#[cfg(test)]
#[cfg(feature = "test-helper")]
impl Deliver {
    pub(crate) fn for_test(tx: Option<SyncSender<Shot>>, pixels_per_point: f32, counters: Arc<Counters>) -> Deliver {
        Deliver { tx, pixels_per_point, counters }
    }
}

/// Where pictures come from.
pub(crate) trait FrameSource: Send {
    /// Asks for one picture of the main window; `deliver` gets it when it is ready.
    fn request(&mut self, ctx: &egui::Context, deliver: Deliver);
}

/// The real source: egui's screenshot of the main window.
pub(crate) struct EguiFrames;

impl FrameSource for EguiFrames {
    fn request(&mut self, ctx: &egui::Context, deliver: Deliver) {
        // Called from `end_frame` of a main-window pass only; ROOT by name all the same.
        let callback = egui::ScreenshotCallback::new(move |image| deliver.deliver(image));
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Screenshot(callback));
    }
}

/// What the worker needs to start a recording.
#[cfg(feature = "test-helper")]
pub(crate) struct Started {
    pub(crate) shots: Receiver<Shot>,
    pub(crate) counters: Arc<Counters>,
    pub(crate) box_points: WireRect,
}

/// The egui side has stopped asking for pictures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg(feature = "test-helper")]
pub(crate) struct Finished {
    pub(crate) asked: u32,
    pub(crate) stopped: bool,
}

/// When the recorder needs the next frame.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg(feature = "test-helper")]
pub(crate) enum Wake {
    None,
    Now,
    After(Duration),
}

/// Why Record was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg(feature = "test-helper")]
pub(crate) enum Refused {
    /// No box was dragged (or it lies outside the window).
    NoBox,
    /// The window is larger than 1920x1080 pixels.
    TooLarge,
}

#[cfg(feature = "test-helper")]
pub(crate) struct Recording {
    pub(crate) box_points: Rect,
    /// egui time of the first collapsed pass (picture 0).
    start: Option<f64>,
    /// The pass that pressed Record has run its step (it still drew the panel).
    collapsed: bool,
    pub(crate) asked: u32,
    pub(crate) counters: Arc<Counters>,
    tx: SyncSender<Shot>,
    pixels_per_point: f32,
    pub(crate) stop: bool,
    /// The worker was told how many pictures were asked for.
    pub(crate) finished: bool,
}

#[cfg(feature = "test-helper")]
impl Recording {
    /// Seconds left of the 5 s, for the countdown.
    pub(crate) fn remaining(&self, now: f64) -> f64 {
        let total = RECORD_MS as f64 / 1000.0;
        self.start.map_or(total, |s| (total - (now - s)).max(0.0))
    }
}

/// The owner's review after a recording: the worker's count, the note, Save or Discard.
#[derive(Debug, Default)]
#[cfg(feature = "test-helper")]
pub(crate) struct Review {
    /// Pictures kept and why the recording ended; `None` until the worker says.
    pub(crate) frames: Option<(u32, EndReason)>,
    pub(crate) note: String,
    pub(crate) saving: bool,
}

/// Where "Record a bug" is.
#[derive(Default)]
#[cfg(feature = "test-helper")]
pub(crate) enum Stage {
    #[default]
    Off,
    /// The box tool is out for a recording; the box lives in `Tools::boxes`.
    Boxing,
    Recording(Recording),
    Review(Review),
}

/// "Record a bug": lives in the helper; only the egui thread touches it.
pub(crate) struct Recorder {
    #[cfg(feature = "test-helper")]
    pub(crate) stage: Stage,
    pub(crate) source: Box<dyn FrameSource>,
    /// One line for the owner, for example [`TOO_LARGE`].
    #[cfg(feature = "test-helper")]
    pub(crate) message: Option<String>,
    /// Enter asked for Record (taken in `input_hook`).
    #[cfg(feature = "test-helper")]
    enter: bool,
    /// Esc asked to put the box away while it waits for Record.
    #[cfg(feature = "test-helper")]
    escape: bool,
    /// The app's state at Record; `publish_state` fills in the editor's part on the next pass.
    #[cfg(feature = "test-helper")]
    pub(crate) state: Option<AppState>,
    #[cfg(feature = "test-helper")]
    pub(crate) wants_state: bool,
}

#[cfg(feature = "test-helper")]
impl Default for Recorder {
    fn default() -> Recorder {
        Recorder { stage: Stage::Off, source: Box::new(EguiFrames), message: None, enter: false, escape: false, state: None, wants_state: false }
    }
}

/// The window's size in points and its points-to-pixels factor.
#[cfg(any(test, feature = "test-helper"))]
pub(crate) fn window(ctx: &egui::Context) -> (Rect, f32) {
    (ctx.content_rect(), ctx.pixels_per_point())
}

#[cfg(feature = "test-helper")]
impl Recorder {
    pub(crate) fn is_recording(&self) -> bool {
        matches!(self.stage, Stage::Recording(_))
    }

    /// "Record a bug": takes out the box tool, after one warm-up shot (S0: the first capture
    /// of a run can take one long frame). Refused in a window larger than 1920x1080 pixels.
    pub(crate) fn begin(&mut self, ctx: &egui::Context, boxes: &mut BoxTool) -> Result<(), Refused> {
        let (screen, ppp) = window(ctx);
        if window_too_large([screen.width(), screen.height()], ppp) {
            self.message = Some(TOO_LARGE.into());
            return Err(Refused::TooLarge);
        }
        self.message = None;
        boxes.arm();
        self.stage = Stage::Boxing;
        self.source.request(ctx, Deliver { tx: None, pixels_per_point: ppp, counters: Arc::default() });
        Ok(())
    }

    /// Puts the box tool away.
    pub(crate) fn cancel(&mut self, boxes: &mut BoxTool) {
        if matches!(self.stage, Stage::Boxing) {
            self.stage = Stage::Off;
            *boxes = BoxTool::Off;
        }
    }

    /// The worker stopped, and the pictures with it: puts everything away, whatever the stage.
    pub(crate) fn reset(&mut self, boxes: &mut BoxTool) {
        self.saved();
        self.message = None;
        (self.enter, self.escape, self.wants_state) = (false, false, false);
        *boxes = BoxTool::Off;
    }

    /// Record: takes the dragged box (clamped to the window) and starts asking for pictures on
    /// the next pass. Returns what the worker needs.
    pub(crate) fn start(&mut self, screen: Rect, ppp: f32, boxes: &mut BoxTool) -> Result<Started, Refused> {
        let BoxTool::Done(rect) = *boxes else { return Err(Refused::NoBox) };
        if !matches!(self.stage, Stage::Boxing) {
            return Err(Refused::NoBox);
        }
        if window_too_large([screen.width(), screen.height()], ppp) {
            self.message = Some(TOO_LARGE.into());
            return Err(Refused::TooLarge);
        }
        let box_points = rect.intersect(screen);
        if !box_points.is_positive() {
            return Err(Refused::NoBox);
        }
        *boxes = BoxTool::Off;
        self.message = None;
        let (tx, shots) = sync_channel(CHANNEL_SLOTS);
        let counters = Arc::new(Counters::default());
        let wire = WireRect { min: [box_points.min.x, box_points.min.y], max: [box_points.max.x, box_points.max.y] };
        self.stage = Stage::Recording(Recording {
            box_points,
            start: None,
            collapsed: false,
            asked: 0,
            counters: Arc::clone(&counters),
            tx,
            pixels_per_point: ppp,
            stop: false,
            finished: false,
        });
        self.wants_state = true;
        Ok(Started { shots, counters, box_points: wire })
    }

    /// Stops a recording early (Esc or a click on the red dot).
    pub(crate) fn stop(&mut self) {
        if let Stage::Recording(rec) = &mut self.stage {
            rec.stop = true;
        }
    }

    /// One main-window pass at egui time `now`, after the helper drew: asks for the next picture
    /// when it is due. Returns [`Finished`] once, when it stops asking, and when it needs the
    /// next frame. While a picture is on its way it wants every frame (S0: the callback comes
    /// about 2 frames after the request, and an idle app would not draw them).
    pub(crate) fn step(&mut self, ctx: &egui::Context, now: f64) -> (Option<Finished>, Wake) {
        let Stage::Recording(rec) = &mut self.stage else { return (None, Wake::None) };
        if !rec.collapsed {
            // The pass that pressed Record still drew the panel: picture 0 comes from the next.
            rec.collapsed = true;
            return (None, Wake::Now);
        }
        let start = *rec.start.get_or_insert(now);
        let elapsed = now - start;
        let every = SHOT_EVERY_MS as f64 / 1000.0;
        let total = RECORD_MS as f64 / 1000.0;
        let mut finished = None;
        if !rec.finished {
            let done = rec.stop || rec.asked >= MAX_FRAMES || elapsed >= total;
            if !done && elapsed >= f64::from(rec.asked) * every {
                let deliver = Deliver { tx: Some(rec.tx.clone()), pixels_per_point: rec.pixels_per_point, counters: Arc::clone(&rec.counters) };
                self.source.request(ctx, deliver);
                rec.asked += 1;
            }
            if rec.stop || rec.asked >= MAX_FRAMES || elapsed >= total {
                rec.finished = true;
                finished = Some(Finished { asked: rec.asked, stopped: rec.stop });
            }
        }
        let on_the_way = rec.counters.delivered.load(Ordering::SeqCst) < rec.asked;
        let wake = if on_the_way {
            Wake::Now
        } else if rec.finished {
            Wake::None
        } else {
            let next = (f64::from(rec.asked) * every).min(total);
            // Also keeps the countdown moving.
            Wake::After(Duration::from_secs_f64((next - elapsed).max(0.0)))
        };
        (finished, wake)
    }

    /// The worker kept `frames` pictures and the recording ended for `reason`: the owner reviews it.
    pub(crate) fn ended(&mut self, frames: u32, reason: EndReason) {
        if matches!(self.stage, Stage::Recording(_) | Stage::Review(_)) {
            let note = match std::mem::take(&mut self.stage) {
                Stage::Review(review) => review.note,
                _ => String::new(),
            };
            self.stage = Stage::Review(Review { frames: Some((frames, reason)), note, saving: false });
        }
    }

    /// Saving failed: the review stays, Save may be pressed again.
    pub(crate) fn save_failed(&mut self) {
        if let Stage::Review(review) = &mut self.stage {
            review.saving = false;
        }
    }

    /// The bug was saved or discarded: the tool is done.
    pub(crate) fn saved(&mut self) {
        self.stage = Stage::Off;
        self.state = None;
    }

    /// Takes the keys of a main-window pass: Esc stops a recording or puts a waiting box away;
    /// Enter presses Record while a box waits and no text box has the keyboard (so the chat's
    /// Enter still sends). Taken keys never reach the app.
    pub(crate) fn input(&mut self, input: &mut RawInput, boxes: &BoxTool, nothing_focused: bool) {
        let recording = self.is_recording();
        let waiting = matches!(self.stage, Stage::Boxing) && matches!(boxes, BoxTool::Done(_));
        if !recording && !waiting {
            return;
        }
        input.events.retain(|event| {
            let Event::Key { key, pressed, modifiers, .. } = event else { return true };
            match key {
                Key::Escape => {
                    if *pressed {
                        if recording {
                            self.stop();
                        } else {
                            self.escape = true;
                        }
                    }
                    false
                }
                Key::Enter if waiting && nothing_focused && *modifiers == Modifiers::NONE => {
                    self.enter |= *pressed;
                    false
                }
                _ => true,
            }
        });
    }

    /// Enter asked for Record since the last call.
    pub(crate) fn take_enter(&mut self) -> bool {
        std::mem::take(&mut self.enter)
    }

    /// Keeps the stage in step with the box tool: Esc (here or in the box tool) or "Point at
    /// it" put the box away.
    pub(crate) fn sync(&mut self, boxes: &mut BoxTool) {
        if std::mem::take(&mut self.escape) {
            self.cancel(boxes);
        }
        if matches!(self.stage, Stage::Boxing) && *boxes == BoxTool::Off {
            self.stage = Stage::Off;
        }
    }
}

/// The rectangle whose outside edge carries the recording outline (`StrokeKind::Outside`), so
/// the stroke lies between [`OUTLINE_GAP`] and `OUTLINE_GAP + OUTLINE_WIDTH` outside the box.
#[cfg(feature = "test-helper")]
pub(crate) fn outline_rect(box_points: Rect) -> Rect {
    box_points.expand(OUTLINE_GAP)
}

/// Where the collapsed mascot goes while recording: where the mascot is now (`home`, centred on
/// it), so it never jumps over the app's controls (T9). Only when that spot touches the box or
/// its outline does it move, to the window corner nearest `home` that stays clear of both.
/// `None`: no corner is clear (a whole-window box), so the mascot, red dot and countdown are hidden.
#[cfg(feature = "test-helper")]
pub(crate) fn collapsed_rect(screen: Rect, box_points: Rect, home: Rect) -> Option<Rect> {
    let keep_out = box_points.expand(OUTLINE_GAP + OUTLINE_WIDTH + 1.0);
    let size = COLLAPSED_SIZE;
    let clear = |r: &Rect| screen.contains_rect(*r) && !r.intersects(keep_out);
    let max = (screen.max - size).max(screen.min);
    let stay = Rect::from_min_size((home.center() - size / 2.0).clamp(screen.min, max), size);
    if clear(&stay) {
        return Some(stay);
    }
    let m = vec2(CORNER_MARGIN, CORNER_MARGIN);
    let corners = [
        screen.right_bottom() - size - m,
        screen.left_top() + m,
        egui::pos2(screen.right() - size.x - m.x, screen.top() + m.y),
        egui::pos2(screen.left() + m.x, screen.bottom() - size.y - m.y),
    ];
    corners
        .into_iter()
        .map(|min| Rect::from_min_size(min, size))
        .filter(clear)
        .min_by(|a, b| a.center().distance(home.center()).total_cmp(&b.center().distance(home.center())))
}

#[cfg(not(feature = "test-helper"))]
impl Default for Recorder {
    fn default() -> Self {
        Self { source: Box::new(EguiFrames) }
    }
}

#[cfg(test)]
pub(crate) mod fake {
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
}

#[cfg(test)]
#[cfg(feature = "test-helper")]
mod tests;
