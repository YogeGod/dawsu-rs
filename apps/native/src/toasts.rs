//! Toasts: short notices in a stack at the bottom right, newest first, errors above the rest. A timed
//! toast goes after five seconds, its clock stopped while the pointer is over the stack; errors and
//! sticky toasts stay until dismissed. Any part queues one with `show`.

use eframe::egui::{self, RichText};
#[cfg(not(test))]
use std::sync::Mutex;

pub const DEFAULT_TOAST_MS: f64 = 5000.0;

/// What a part asks for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Input {
    /// `info` when empty; `success`, `warning` or `error`.
    pub tone: &'static str,
    pub title: String,
    pub body: String,
    pub sticky: bool,
    /// What it says is about the open map, and over when the next one opens.
    pub about_map: bool,
    pub duration_ms: Option<f64>,
    /// The Export whose unsaved difficulty this can save. The offer itself comes from the application.
    pub saves_after: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    pub id: u64,
    pub tone: &'static str,
    pub title: String,
    pub body: String,
    pub sticky: bool,
    pub about_map: bool,
    pub remaining_ms: Option<f64>,
    pub started_at: Option<f64>,
    pub saves_after: Option<u64>,
}

/// What the application says about the difficulty an Export came from, read again every frame.
struct Offer {
    write_id: u64,
    name: String,
    also_exports: bool,
    busy: bool,
}

/// "Load a Drum VST3 instrument first." is a step you skipped, so a hint: nothing broke.
pub(crate) fn error_tone(error: &str) -> &'static str {
    if error.ends_with(" first.") { "warning" } else { "error" }
}

/// Errors stay until the user dismisses them.
pub fn make_toast(input: &Input, id: u64) -> Toast {
    let tone = if input.tone.is_empty() { "info" } else { input.tone };
    let sticky = input.sticky || tone == "error" || input.saves_after.is_some();
    Toast {
        id,
        tone,
        title: if input.title.is_empty() { "Notice".into() } else { input.title.clone() },
        body: input.body.clone(),
        sticky,
        about_map: input.about_map,
        remaining_ms: if sticky { None } else { Some(input.duration_ms.unwrap_or(DEFAULT_TOAST_MS)) },
        started_at: None,
        saves_after: input.saves_after,
    }
}

/// Newest first; the same message again replaces its card, and duplicate non-sticky `"Saved"` toasts
/// coalesce so a single save plus its post-save sweep never stacks two `"Saved"` cards; over the cap
/// the oldest timed toast goes, a sticky one never.
pub fn push_toast(list: &[Toast], item: Toast, cap: usize) -> Vec<Toast> {
    let coalesce_saved = !item.sticky && item.title == "Saved";
    let same = |t: &Toast| (t.tone, &t.title, &t.body) == (item.tone, &item.title, &item.body);
    let mut next = vec![item.clone()];
    next.extend(list.iter().filter(|t| !same(t) && !(coalesce_saved && !t.sticky && t.title == "Saved")).cloned());
    while next.len() > cap {
        let Some(oldest) = next.iter().rposition(|t| !t.sticky) else { break };
        next.remove(oldest);
    }
    next
}

/// Starts (or restarts) a timed toast's clock at `now`.
pub fn resume_toast(toast: &Toast, now: f64) -> Toast {
    if toast.sticky {
        return toast.clone();
    }
    Toast { started_at: Some(now), ..toast.clone() }
}

/// Stops a timed toast's clock, keeping only the time it has left.
pub fn pause_toast(toast: &Toast, now: f64) -> Toast {
    match (toast.sticky, toast.started_at, toast.remaining_ms) {
        (false, Some(started), Some(left)) => Toast { remaining_ms: Some((left - (now - started)).max(0.0)), started_at: None, ..toast.clone() },
        _ => toast.clone(),
    }
}

#[cfg(not(test))]
static QUEUE: Mutex<Vec<Input>> = Mutex::new(Vec::new());

#[cfg(test)]
thread_local! {
    static QUEUE: std::cell::RefCell<Vec<Input>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn take_queued() -> Vec<Input> {
    #[cfg(not(test))]
    {
        std::mem::take(&mut *QUEUE.lock().unwrap_or_else(|e| e.into_inner()))
    }
    #[cfg(test)]
    {
        QUEUE.with(|q| std::mem::take(&mut *q.borrow_mut()))
    }
}

/// Queues a toast for the stack's next frame.
pub fn show(input: Input) {
    #[cfg(not(test))]
    QUEUE.lock().unwrap_or_else(|e| e.into_inner()).push(input);
    #[cfg(test)]
    QUEUE.with(|q| q.borrow_mut().push(input));
}

/// The messages take no keys: with the pointer over one, the timeline keeps its shortcuts.
pub fn area_id() -> egui::Id {
    egui::Id::unique("toast-stack")
}

/// The stack between frames.
#[derive(Default)]
pub struct Stack {
    list: Vec<Toast>,
    next_id: u64,
    hovered: bool,
    offer: Option<Offer>,
    /// A click on Save: the write it belongs to, and whether the message said that it also exports.
    save_clicked: Option<(u64, bool)>,
}

impl Stack {
    /// Takes away what was said about the map that was open until now.
    pub fn close_about_map(&mut self) {
        self.list.retain(|toast| !toast.about_map);
    }

    /// Runs the Save that was clicked, and asks what is still unsaved. A message whose Export is over
    /// becomes an ordinary one and goes by itself.
    pub fn follow_export(&mut self, app: &mut dawsu_application::Application) {
        if let Some((write_id, also_exports)) = self.save_clicked.take()
            && let Err(why) = app.save_after_export(write_id, also_exports)
        {
            show(Input { tone: "warning", title: "Not saved".into(), body: why.into(), about_map: true, ..Input::default() });
        }
        self.offer = app.unsaved_after_export().map(|unsaved| Offer {
            write_id: unsaved.write_id,
            name: crate::export::difficulty_name(&unsaved.source),
            also_exports: unsaved.also_exports,
            busy: unsaved.busy,
        });
        let offered = self.offer.as_ref().map(|offer| offer.write_id);
        for toast in self.list.iter_mut().filter(|toast| toast.saves_after.is_some() && toast.saves_after != offered) {
            (toast.saves_after, toast.sticky, toast.remaining_ms, toast.started_at) = (None, false, Some(DEFAULT_TOAST_MS), None);
        }
    }

    /// Takes the queued toasts, drops the expired ones and draws the rest.
    pub fn ui(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time) * 1000.0;
        for input in take_queued() {
            self.next_id += 1;
            let mut item = make_toast(&input, self.next_id);
            if !self.hovered {
                item = resume_toast(&item, now);
            }
            self.list = push_toast(&self.list, item, 3);
        }
        if !self.hovered {
            for toast in self.list.iter_mut().filter(|toast| !toast.sticky && toast.started_at.is_none()) {
                toast.started_at = Some(now);
            }
        }
        self.list.retain(|t| !matches!((t.started_at, t.remaining_ms), (Some(s), Some(left)) if now - s >= left));
        if self.list.is_empty() {
            self.hovered = false;
            return;
        }
        if let Some(soonest) = self.list.iter().filter_map(|t| Some(t.remaining_ms? - (now - t.started_at?))).reduce(f64::min) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64((soonest / 1000.0).max(0.0)));
        }
        let p = crate::theme::palette();
        let width = 380f32.min(ctx.content_rect().width() - 32.0);
        let (mut dismiss, mut save) = (None, None);
        let area = egui::Area::new(area_id())
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::RIGHT_BOTTOM, [-16.0, -46.0 - crate::problems::card::height(ctx)])
            .show(ctx, |ui| {
                ui.set_width(width);
                let errors = self.list.iter().filter(|t| t.tone == "error");
                let others = self.list.iter().filter(|t| t.tone != "error");
                for t in errors.chain(others) {
                    let bar = match t.tone {
                        "warning" => p.warning,
                        "success" => p.play,
                        "error" => p.error,
                        _ => p.accent,
                    };
                    // Toasts: the shared popover surface on the chrome fill, so they read as status.
                    crate::theme::popover().fill(p.chrome).inner_margin(egui::Margin { left: 14, right: 12, top: 12, bottom: 12 }).show(ui, |ui| {
                        ui.set_width(width - 26.0);
                        ui.horizontal_top(|ui| {
                            let (rect, _) = ui.allocate_exact_size(egui::vec2(3.0, 18.0), egui::Sense::hover());
                            ui.painter().rect_filled(rect, crate::theme::RADIUS_MARK, bar);
                            ui.add_space(8.0);
                            ui.vertical(|ui| {
                                ui.set_max_width(ui.available_width() - crate::chrome::corner_room(12.0));
                                ui.label(RichText::new(&t.title).strong());
                                if !t.body.is_empty() {
                                    ui.label(RichText::new(&t.body).small().color(p.secondary));
                                }
                                if let Some(offer) = self.offer.as_ref().filter(|offer| t.saves_after == Some(offer.write_id))
                                    && save_offer(ui, offer)
                                {
                                    save = Some((offer.write_id, offer.also_exports));
                                }
                            });
                        });
                        if crate::chrome::corner_close(ui, 12.0, "Dismiss", "Dismiss").clicked() {
                            dismiss = Some(t.id);
                        }
                    });
                    ui.add_space(10.0);
                }
            });
        if save.is_some() {
            self.save_clicked = save;
            ctx.request_repaint();
        }
        if let Some(id) = dismiss {
            self.list.retain(|t| t.id != id);
        }
        // Hovering the stack stops every clock; leaving it starts them again.
        let hovered = !self.list.is_empty() && ctx.pointer_hover_pos().is_some_and(|pos| area.response.rect.contains(pos));
        if hovered != self.hovered {
            self.hovered = hovered;
            self.list = self.list.iter().map(|t| if hovered { pause_toast(t, now) } else { resume_toast(t, now) }).collect();
        }
    }
}

/// What an Export left unsaved, with its Save button. True when that was clicked.
fn save_offer(ui: &mut egui::Ui, offer: &Offer) -> bool {
    let p = crate::theme::palette();
    let small = |text: String, ink| egui::Label::new(RichText::new(text).small().color(ink)).wrap();
    ui.add_space(4.0);
    ui.add(small(format!("[{}] still has unsaved edits.", offer.name), p.warning));
    if offer.also_exports {
        ui.add(small("Save also exports to selected difficulties when possible. Up-to-date difficulties are skipped.".into(), p.secondary));
    }
    ui.add_space(4.0);
    let button = egui::Button::new(RichText::new(format!("Save [{}]", offer.name)).size(12.0)).truncate();
    crate::controls::add_enabled(ui, !offer.busy, button).on_disabled_hover_text("Wait for the current job to finish").clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(tone: &'static str, title: &str) -> Input {
        Input { tone, title: title.into(), ..Input::default() }
    }

    fn ids(list: &[Toast]) -> Vec<u64> {
        list.iter().map(|t| t.id).collect()
    }

    /// Tauri's toasts.test.mjs, case for case (the action and markup cases aside).
    /// Recording of 19 December: a refused shortcut key pressed twice left two equal error cards.
    #[test]
    fn the_same_message_twice_is_one_card() {
        let refused = |id| make_toast(&Input { tone: "error", title: "Shortcut".into(), body: "This key is unavailable.".into(), ..Input::default() }, id);
        let other = make_toast(&input("error", "Shortcut"), 2);
        let list = push_toast(&push_toast(&push_toast(&[], refused(1), 3), other, 3), refused(3), 3);
        assert_eq!(ids(&list), [3, 2], "the newest copy stays, a different text keeps its own card");
    }

    #[test]
    fn toasts_behave_as_tauri_s() {
        let toast = make_toast(&input("", "Saved"), 7);
        assert_eq!(
            (toast.id, toast.tone, toast.title.as_str(), toast.body.as_str(), toast.sticky, toast.remaining_ms),
            (7, "info", "Saved", "", false, Some(5000.0))
        );
        assert_eq!(make_toast(&Input { duration_ms: Some(1200.0), ..Input::default() }, 1).remaining_ms, Some(1200.0));
        assert_eq!(make_toast(&Input::default(), 2).title, "Notice");

        assert!(make_toast(&input("error", "Save failed"), 1).sticky);
        assert!(make_toast(&Input { sticky: true, ..Input::default() }, 3).sticky);
        assert!(!make_toast(&input("warning", ""), 4).sticky);
        assert_eq!(make_toast(&input("error", ""), 5).remaining_ms, None);

        let list = push_toast(&push_toast(&[], make_toast(&input("", "one"), 1), 3), make_toast(&input("", "two"), 2), 3);
        assert_eq!(ids(&list), [2, 1]);

        let mut list = Vec::new();
        for id in 1..=4 {
            list = push_toast(&list, make_toast(&input("error", &id.to_string()), id), 3);
        }
        assert_eq!(ids(&list), [4, 3, 2, 1]);

        let mut list = Vec::new();
        for (id, tone) in [(1, ""), (2, "error"), (3, ""), (4, "")] {
            list = push_toast(&list, make_toast(&input(tone, &id.to_string()), id), 3);
        }
        assert_eq!(ids(&list), [4, 3, 2]);
        list = push_toast(&list, make_toast(&input("", "5"), 5), 3);
        assert_eq!(ids(&list), [5, 4, 2]);

        let mut list = Vec::new();
        for id in 1..=3 {
            list = push_toast(&list, make_toast(&input("", &id.to_string()), id), 2);
        }
        assert_eq!(ids(&list), [3, 2]);

        let mut toast = resume_toast(&make_toast(&Input { duration_ms: Some(5000.0), ..Input::default() }, 1), 1000.0);
        toast = pause_toast(&toast, 3000.0);
        assert_eq!(toast.remaining_ms, Some(3000.0));
        toast = resume_toast(&toast, 13000.0);
        assert_eq!(toast.remaining_ms, Some(3000.0));
        assert_eq!(pause_toast(&toast, 14000.0).remaining_ms, Some(2000.0));

        let toast = pause_toast(&resume_toast(&make_toast(&Input { duration_ms: Some(1000.0), ..Input::default() }, 1), 0.0), 400.0);
        assert_eq!(pause_toast(&toast, 900.0).remaining_ms, Some(600.0));
        assert_eq!(pause_toast(&resume_toast(&toast, 0.0), 5000.0).remaining_ms, Some(0.0));

        let sticky = make_toast(&input("error", ""), 1);
        assert_eq!(resume_toast(&sticky, 10.0), sticky);
        assert_eq!(pause_toast(&sticky, 20.0), sticky);

        // Coalescing: a second non-sticky "Saved" toast replaces the first instead of stacking.
        let first_saved = make_toast(&Input { tone: "success", title: "Saved".into(), body: "Saved with backup".into(), ..Input::default() }, 10);
        let second_saved = make_toast(
            &Input { tone: "success", title: "Saved".into(), body: "Saved with backup · Removed 3 unused sample files".into(), ..Input::default() },
            11,
        );
        let other = make_toast(&input("info", "Other"), 12);
        let list = push_toast(&push_toast(&push_toast(&[], first_saved, 4), other, 4), second_saved, 4);
        assert_eq!(ids(&list), [11, 12]);
        assert!(list[0].body.contains("Removed 3 unused"));
    }
}
