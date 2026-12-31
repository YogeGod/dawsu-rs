//! The transport bar: go to the first or last object, cycle, stop, play, record, the time readout
//! (click it to type a time), the selection, and the tempo and meter at the playhead.

use dawsu_application::{Application, presentation::musical_position_text};
use eframe::egui::{self, RichText};

/// The Playhead group (Tauri `PlayheadGroup`): Follow keeps the playhead in view (3-state
/// `FollowMode`: `Off | Active(PageScroll | StationaryCursor) | Suspended` with amber indicator),
/// Centre keeps it in the middle while following, Return goes back to the playback start on stop.
pub fn playhead_group_compact(ui: &mut egui::Ui, app: &mut Application, follow: &mut crate::follow_ui::FollowState, compact: bool) {
    let ready = app.document().is_some() && !app.is_busy();
    let follow_pref = crate::menus::toggle(app, "follow").unwrap_or(false);
    let style = follow.style();
    follow.mode = follow.mode.sync(follow_pref, style).on_playback_state(app.is_playing(), style);
    let suspended = follow.mode.is_suspended();
    let follow_lit = !follow.mode.is_off();
    let returns = crate::menus::toggle(app, "returnOnStop").unwrap_or(false);
    let p = crate::theme::palette();
    let show_label = !compact && ui.ctx().content_rect().width() >= 2040.0;
    crate::ribbon::group_row(ui, |ui| {
        if show_label {
            ui.add_space(7.0);
            let (glyph, _) = ui.allocate_exact_size(egui::vec2(9.0, 16.0), egui::Sense::hover());
            ui.painter().vline(glyph.left() + 4.5, glyph.y_range(), egui::Stroke::new(1.0, p.focus));
            let cap = if suspended { p.warning } else { p.accent };
            ui.painter().add(egui::Shape::convex_polygon(
                vec![glyph.left_top(), glyph.right_top(), egui::pos2(glyph.left() + 4.5, glyph.top() + 5.0)],
                cap,
                egui::Stroke::NONE,
            ));
            ui.label(RichText::new("Playhead").font(crate::theme::medium(13.0)).color(p.secondary));
            ui.add_space(4.0);
        }
        let toggle = |ui: &mut egui::Ui, enabled: bool, name: &str, label: &str, on: bool, paused: bool, tip: &str, disabled_tip: &str| {
            crate::controls::enabled_ui(ui, enabled, |ui| {
                let size = egui::vec2(26.0, 26.0);
                let btn = if paused {
                    crate::chrome::icon_button(ui, name, size, 15.0, egui::Color32::TRANSPARENT, p.warning, true, egui::Color32::BLACK)
                } else {
                    crate::controls::icon_toggle(ui, name, size, 15.0, on)
                };
                btn.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, on, label));
                btn.on_hover_text(tip).on_disabled_hover_text(disabled_tip).clicked()
            })
            .inner
        };
        let busy_tip = if app.document().is_none() { "Open a map difficulty first." } else { "Wait for the current background operation to finish." };
        let follow_tip = if suspended {
            "Follow paused during timeline edit. Click to resume (stopping also resumes)."
        } else {
            "Follow: scroll the timeline to keep the playhead visible"
        };
        if toggle(ui, ready, "LocateFixed", "Follow", follow_lit, suspended, follow_tip, busy_tip) {
            follow.on_follow_clicked(app);
        }
        let center_disabled_tip = if !ready { busy_tip } else { "Turn on Follow first to center the playhead." };
        if toggle(
            ui,
            ready && follow_lit,
            "Crosshair",
            "Center",
            follow.centre,
            false,
            "Center: keep the playhead in the middle while following",
            center_disabled_tip,
        ) {
            follow.on_centre_clicked();
        }
        if toggle(ui, ready, "UndoDot", "Return on stop", returns, false, "Return to the playback start when stopping", busy_tip) {
            crate::menus::set_toggle(app, "returnOnStop", !returns);
        }
    });
}

/// The playhead time as the readout shows it: `01:46.052`.
pub fn clock(ms: f64) -> String {
    let whole = ms.max(0.0).floor() as u64;
    format!("{:02}:{:02}.{:03}", whole / 60000, whole / 1000 % 60, whole % 1000)
}

pub use dawsu_editor::modding::parse_time;

/// What the readout says on a typed time that does not read, until it is fixed or closed.
const INVALID_TIME_HINT: &str = "Type a time such as 01:54.385, 01:54:385 or 114.5, then press Enter (Esc cancels)";

/// What the readout is doing: showing the time, or holding the text being typed.
#[derive(Default)]
pub struct Transport {
    /// Count and first selected hit from the scene. The copied modding stamp
    /// can point to an earlier slider head or spinner start.
    pub(crate) selection_summary: Option<(usize, f64)>,
    typing: Option<String>,
    /// One-shot flag to request focus on the frame the jump-to-time input opens.
    focus_needed: bool,
    /// One-shot flag to select all characters in the clock `TextEdit` when opened (`Ctrl+G` or click).
    select_all_on_open: bool,
    /// Last timestamp jumped to via Enter in the clock box so the timeline pans it into view.
    jumped_ms: Option<f64>,
    /// Enter was pressed on a time that does not read: the field stays open and says what to type.
    invalid: bool,
    /// The ◂ tab folded the go-to-start and go-to-end buttons away.
    collapsed: bool,
    /// True on the read-only Overview screen so Record cannot be armed there.
    pub(crate) read_only: bool,
}

impl Transport {
    /// Opens the transport clock input pre-filled with `position_ms` and selects all text so
    /// typing or pasting an osu! timestamp (`01:23:456 (1,2) -`) replaces immediately (`Ctrl+G`).
    pub fn open_jump(&mut self, position_ms: f64) {
        self.typing = Some(clock(position_ms));
        self.focus_needed = true;
        self.select_all_on_open = true;
        self.invalid = false;
    }

    /// Takes any timestamp jumped to on the previous frame so the editor can pan the playhead into view.
    pub fn take_jumped_ms(&mut self) -> Option<f64> {
        self.jumped_ms.take()
    }
}

/// Keep the transport in a single outline. Narrow layouts move secondary
/// readouts and navigation to the header menu. Once the skip controls leave,
/// the smallest editor can show the selected hit count and start again.
pub fn show(
    ui: &mut egui::Ui,
    app: &mut Application,
    state: &mut Transport,
    selection: Option<&str>,
    playback_start: dawsu_application::presentation::PlaybackStart,
    trim: usize,
) {
    use crate::chrome;
    let p = crate::theme::palette();
    let has_map = app.document().is_some();
    let combined_tempo = trim == 1 && (900.0..=1100.0).contains(&ui.ctx().content_rect().width());
    let narrow = trim >= 3 || combined_tempo;
    let compact_selection = narrow && ui.ctx().content_rect().width() < crate::ribbon::STACK_WIDTH;
    let large = crate::top_bar::large_clock(ui.ctx());
    let clock_size = if large { 21. } else { 18. };
    let clock_width = if large { 133. } else { 113. };
    let key_size = egui::vec2(if narrow { 25. } else { 34. }, 30.);
    const BAR_H: f32 = 40.0;
    const ROW_H: f32 = 34.0;
    let avail = ui.available_rect_before_wrap();
    let outer_bounds = if ui.layout().cross_align == egui::Align::Center && avail.height() > BAR_H && avail.height() < 120.0 {
        let top = avail.center().y - BAR_H * 0.5;
        egui::Rect::from_min_max(egui::pos2(avail.left(), top), egui::pos2(avail.right(), top + BAR_H))
    } else {
        avail
    };
    ui.scope_builder(egui::UiBuilder::new().max_rect(outer_bounds), |ui| {
        // Connected outer capsule uniting the transport buttons well and the readout well
        // (`inner_margin(4, 2)` + `1 px` stroke = `5×3` total margin around the `34 px` row = `40 px`).
        egui::Frame::new()
            .fill(p.canvas)
            .stroke(egui::Stroke::new(1.0, p.border))
            .corner_radius(crate::theme::RADIUS_PANEL)
            .inner_margin(egui::Margin::symmetric(4, 2))
            .show(ui, |ui| {
                ui.set_height(ROW_H);
                ui.spacing_mut().item_spacing.x = if narrow { 4. } else { 8. };
                ui.horizontal_centered(|ui| {
                    crate::controls::enabled_ui(ui, has_map, |ui| {
                        egui::Frame::new()
                            .fill(egui::Color32::TRANSPARENT)
                            .corner_radius(crate::theme::RADIUS_SMALL)
                            .inner_margin(egui::Margin::symmetric(1, 2))
                            .show(ui, |ui| {
                                ui.set_height(30.0);
                                ui.spacing_mut().item_spacing.x = if narrow { 2. } else { 4. };
                                ui.horizontal_centered(|ui| {
                                    let playing = app.transport_playing();
                                    let cycle = app.cycle_enabled();
                                    let armed = app.tap_recording_armed();
                                    let seg = |ui: &mut egui::Ui, name: &str, on: bool, ink: egui::Color32| {
                                        let fill = match name {
                                            "Repeat2" if cycle => egui::Color32::from_rgb(52, 45, 34),
                                            "Play" => egui::Color32::from_rgb(22, 55, 46),
                                            _ => p.control,
                                        };
                                        let lit = if name == "Repeat2" { fill } else { p.selected };
                                        chrome::icon_button(ui, name, key_size, 16., fill, lit, on, ink)
                                    };
                                    let tab = (trim < 3).then(|| {
                                        chrome::icon_button_radius(
                                            ui,
                                            if state.collapsed { "ChevronRight" } else { "ChevronLeft" },
                                            egui::vec2(18.0, 30.0),
                                            12.0,
                                            egui::Color32::from_rgb(30, 30, 30),
                                            p.selected,
                                            false,
                                            egui::Color32::from_rgb(152, 152, 159),
                                            crate::theme::CONTROL,
                                        )
                                    });
                                    if tab.is_some_and(|tab| tab.on_hover_text("Go to start and Go to end").clicked()) {
                                        state.collapsed = !state.collapsed;
                                    }
                                    if !state.collapsed && trim < 3 {
                                        if seg(ui, "SkipBack", false, p.text).on_hover_text("Go to start (Z; twice: the song's start)").clicked() {
                                            app.command("first");
                                        }
                                        if seg(ui, "SkipForward", false, p.text).on_hover_text("Go to end (V; twice: the song's end)").clicked() {
                                            app.command("last");
                                        }
                                    }
                                    if seg(ui, "Repeat2", cycle, if cycle { crate::cycle_ruler::loop_ink(&p) } else { p.text })
                                        .on_hover_text("Cycle between L and R")
                                        .clicked()
                                    {
                                        app.set_cycle(!cycle);
                                    }
                                    if seg(ui, "Square", !playing, p.text).on_hover_text("Stop").clicked() {
                                        app.command("stop");
                                    }
                                    if seg(ui, "Play", playing, p.play).on_hover_text("Play or pause (Space)").clicked() {
                                        app.play_pause_from(playback_start.position(app));
                                    }
                                    let rec_resp = crate::controls::enabled_ui(ui, !state.read_only, |ui| {
                                        chrome::icon_button_radius(
                                            ui,
                                            "Circle",
                                            key_size,
                                            15.0,
                                            p.control,
                                            egui::Color32::from_rgb(0x4a, 0x1c, 0x1a),
                                            armed && !state.read_only,
                                            if state.read_only {
                                                p.disabled
                                            } else if armed {
                                                p.error
                                            } else {
                                                p.secondary
                                            },
                                            crate::theme::CONTROL,
                                        )
                                    })
                                    .inner
                                    .on_disabled_hover_text("Open a difficulty in the editor to record")
                                    .on_hover_text(if armed {
                                        "Stop MIDI recording and add the notes"
                                    } else {
                                        "Arm MIDI recording"
                                    });
                                    if !state.read_only && rec_resp.clicked() {
                                        let divisor = app.document().map(|d| d.composer.spacing.divisions());
                                        let (tone, title, body) = match app.toggle_midi_recording(None, None, divisor) {
                                            Ok(status) => record_toast(&status),
                                            Err(error) => ("error", "MIDI Record", error),
                                        };
                                        crate::toasts::show(crate::toasts::Input { tone, title: title.into(), body, ..Default::default() });
                                    }
                                });
                            });
                    });
                    egui::Frame::new().fill(p.ruler).corner_radius(crate::theme::RADIUS_SMALL).inner_margin(egui::Margin::symmetric(0, 0)).show(ui, |ui| {
                        let mut p = p;
                        p.text = crate::schemes::text_on(p.text, p.ruler);
                        p.muted = crate::schemes::text_on(p.muted, p.ruler);
                        ui.set_height(34.0);
                        ui.spacing_mut().item_spacing.x = if narrow { 4. } else { 9. };
                        ui.horizontal_centered(|ui| {
                            let position = app.visual_position_ms();
                            match &mut state.typing {
                                None => {
                                    let label = egui::Button::new(RichText::new(clock(position)).font(egui::FontId::monospace(clock_size)).color(p.text))
                                        .frame(false)
                                        .min_size(egui::vec2(clock_width, 34.0));
                                    if crate::controls::add_enabled(ui, has_map, label)
                                        .on_hover_text("Click or press Ctrl+G to jump to a time (e.g. 01:54:385)")
                                        .clicked()
                                    {
                                        state.open_jump(position);
                                    }
                                }
                                Some(text) => {
                                    let edit_id = ui.make_persistent_id("transport-clock-edit");
                                    let focus_now = std::mem::take(&mut state.focus_needed);
                                    if state.select_all_on_open && !focus_now && ui.memory(|m| m.has_focus(edit_id)) {
                                        state.select_all_on_open = false;
                                        let mut edit_state = egui::TextEdit::load_state(ui.ctx(), edit_id).unwrap_or_default();
                                        let len = text.chars().count();
                                        edit_state
                                            .cursor
                                            .set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(len))));
                                        edit_state.store(ui.ctx(), edit_id);
                                    }
                                    let mut field = egui::TextEdit::singleline(text)
                                        .id(edit_id)
                                        .desired_width(clock_width - 8.)
                                        .font(egui::FontId::monospace(clock_size))
                                        .return_key(None);
                                    if state.invalid {
                                        field = field.text_color(p.error);
                                    }
                                    let edit = ui.add(field);
                                    edit.widget_info(|| {
                                        let mut info = egui::WidgetInfo::text_edit(true, text.as_str(), text.as_str(), "01:54:385");
                                        info.label = Some("Jump to time".into());
                                        info
                                    });
                                    if focus_now {
                                        edit.request_focus();
                                        if state.select_all_on_open {
                                            state.select_all_on_open = false;
                                            let mut edit_state = egui::TextEdit::load_state(ui.ctx(), edit_id).unwrap_or_default();
                                            let len = text.chars().count();
                                            edit_state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                                                egui::text::CCursor::new(0),
                                                egui::text::CCursor::new(len),
                                            )));
                                            edit_state.store(ui.ctx(), edit_id);
                                        }
                                        ui.ctx().request_repaint();
                                    }
                                    if edit.changed() {
                                        state.invalid = false;
                                    }
                                    if state.invalid {
                                        // An outline and a tip, not a label beside it: the readout keeps its width.
                                        ui.painter().rect_stroke(
                                            edit.rect.expand(1.0),
                                            crate::theme::RADIUS_SMALL,
                                            egui::Stroke::new(1.5, p.error),
                                            egui::StrokeKind::Outside,
                                        );
                                        edit.show_tooltip_text(INVALID_TIME_HINT);
                                    }
                                    let (enter, escape) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
                                    if enter {
                                        match parse_time(text) {
                                            Some(ms) => {
                                                app.seek(ms);
                                                state.jumped_ms = Some(ms);
                                                state.typing = None;
                                            }
                                            None => state.invalid = true,
                                        }
                                    } else if escape || edit.lost_focus() {
                                        state.typing = None;
                                    }
                                    if state.typing.is_none() {
                                        state.invalid = false;
                                    }
                                }
                            }
                            let text = musical_position_text(app, position).unwrap_or_default();
                            let mut fields = text.split(" · ").skip(1);
                            let (tempo, meter) = (fields.next().unwrap_or("–").trim_end_matches(" BPM").to_string(), fields.next().unwrap_or("–").to_string());
                            let cell = |ui: &mut egui::Ui, value: &str, caption: &str, size: f32, ink: egui::Color32| {
                                chrome_divider(ui);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 0.0;
                                    ui.add_space(2.0);
                                    ui.add(egui::Label::new(RichText::new(value).font(egui::FontId::monospace(size)).color(ink)).extend());
                                    ui.add(egui::Label::new(RichText::new(caption).font(crate::theme::semibold(10.0)).color(p.muted)).extend());
                                })
                                .response
                                .rect
                            };
                            let row = ui.max_rect();
                            let signature = if trim < 1 {
                                cell(ui, &tempo, "BPM", 13.0, p.text);
                                cell(ui, &meter, "TIME", 13.0, p.text)
                            } else if combined_tempo {
                                cell(ui, &tempo, &format!("BPM · {meter}"), 12., p.text)
                            } else {
                                cell(ui, &meter, "TIME", 12., p.text)
                            };
                            if has_map && !app.is_busy() {
                                let signature = signature.with_min_y(row.top()).with_max_y(row.bottom());
                                let resp = ui.interact(signature, ui.make_persistent_id("transport-meter"), egui::Sense::click());
                                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Time signatures"));
                                if resp.hovered() {
                                    ui.painter().hline(signature.x_range(), signature.bottom(), egui::Stroke::new(1., p.accent));
                                }
                                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Edit time signatures").clicked() {
                                    crate::time_sig::request_open();
                                }
                            }
                            match selection {
                                _ if state.read_only => {}
                                _ if crate::strip::separate_panel_row(ui.ctx()) && ui.ctx().content_rect().width() >= crate::ribbon::STACK_WIDTH => {}
                                _ if trim >= 2 && !(compact_selection && selection.is_some()) => {}
                                Some(stamp) => {
                                    chrome_divider(ui);
                                    selection_cell(ui, stamp, state.selection_summary, compact_selection);
                                }
                                None => {
                                    cell(ui, "No selection", "SELECTION", 13.0, p.muted);
                                }
                            }
                            ui.add_space(0.0);
                        });
                    });
                });
            });
    });
}

/// The readout's SELECTION cell: a frameless button that copies the full modding timestamp.
fn selection_cell(ui: &mut egui::Ui, stamp: &str, summary: Option<(usize, f64)>, compact: bool) {
    let p = crate::theme::palette();
    let (caption, time) = match summary {
        Some((count, start)) => (if count == 1 { "1 hit".to_owned() } else { format!("{count} hits") }, clock(start)),
        None => ("Selection".to_owned(), parse_time(stamp).map(clock).unwrap_or_else(|| stamp.to_owned())),
    };
    let pink = p.hit_selection_text(p.ruler);
    let title = ui.painter().layout_no_wrap(caption, crate::theme::semibold(12.), pink);
    let readout = ui.painter().layout_no_wrap(time, egui::FontId::monospace(if compact { 12. } else { 13. }), crate::schemes::text_on(p.text, p.ruler));
    let width = title.size().x.max(readout.size().x).max(if compact { 66. } else { 80. });
    let (rect, value) = ui.allocate_exact_size(egui::vec2(width, 34.), egui::Sense::click());
    ui.painter().galley(rect.left_center() - egui::vec2(0., 8. + title.size().y / 2.), title, pink);
    ui.painter().galley(rect.left_center() + egui::vec2(0., 8. - readout.size().y / 2.), readout, p.text);
    // A screen reader hears the full stamp and what a click does, not the cut readout.
    let action = if compact { "Copy selection" } else { "Copy" };
    value.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{action} {stamp}")));
    // The button has no frame, so a keyboard user on it sees the focus outline instead (WCAG 2.4.7).
    if value.has_focus() {
        ui.painter().rect_stroke(value.rect.expand(2.0), crate::theme::RADIUS_SMALL, egui::Stroke::new(1.5, p.focus_text()), egui::StrokeKind::Outside);
    }
    let tip = format!("{stamp}\nClick to copy it for a mod post");
    if value.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip).clicked() {
        copy_selection(ui.ctx(), stamp);
    }
}

/// Copies the selection's modding timestamp and says so in a toast (the SELECTION cell and the
/// header's `…` menu in a narrow window).
pub(crate) fn copy_selection(ctx: &egui::Context, stamp: &str) {
    ctx.copy_text(stamp.to_string());
    crate::toasts::show(copy_toast(stamp));
}

fn copy_toast(stamp: &str) -> crate::toasts::Input {
    crate::toasts::Input { tone: "success", title: format!("Copied {stamp}"), body: "Paste it into your mod post.".into(), ..Default::default() }
}

/// The readout's 1 × 22 px dividers (`#2b2b30`).
fn chrome_divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(1.0, 22.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, crate::theme::palette().border);
}

/// True while the readout holds typed text, so Space types a space instead of playing.
pub fn typing(state: &Transport) -> bool {
    state.typing.is_some()
}

/// What the record button says it did, as (tone, title, body).
pub fn record_toast(status: &dawsu_application::MidiRecordStatus) -> (&'static str, &'static str, String) {
    if status.armed {
        return match &status.port_name {
            None => ("info", "Tap recording armed", "Press Space to play and tap A–;. Press Esc or click Record again to commit as one Undo step.".into()),
            Some(port) => ("info", "MIDI recording armed", format!("Listening on {port}. Press Space to play and record.")),
        };
    }
    match status.committed_notes {
        0 => ("info", "MIDI recording stopped", "No notes were recorded.".into()),
        n => {
            let what = if status.keysounds { "note" } else { "hit" };
            ("success", "MIDI recorded", format!("Added {n} {what}{}. Press Ctrl+Z to undo.", if n == 1 { "" } else { "s" }))
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/transport.rs"]
mod tests;
