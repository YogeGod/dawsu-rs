//! Preferences: the tabs of the App scope, plus the This map scope. Every choice applies the moment
//! it is made; Close only closes. Colours lives in `schemes.rs`.

use crate::colour::js_number;
use dawsu_application::desktop_services::AudioOutputSettingsSnapshot;
use dawsu_application::folders::Folder;
use dawsu_application::{Application, OutputBackend};
use eframe::egui::{self, RichText};

pub(crate) mod data;
mod devices;
mod general;
mod shortcuts;
use devices::{audio, midi_and_vst3};
use general::{editor_view, folders, general, this_map};
use shortcuts::{capture, shortcuts};

pub const SCALES: [u32; 7] = [90, 100, 110, 125, 150, 175, 200];

fn scale_file() -> std::path::PathBuf {
    data::folder().join("ui-scale.txt")
}

/// Reads the persisted interface scale (0.9..=2.0), defaulting to 1.0.
pub fn read_scale() -> f32 {
    std::fs::read_to_string(scale_file()).ok().and_then(|s| s.trim().parse::<f32>().ok()).filter(|v| v.is_finite()).map(|v| v.clamp(0.9, 2.0)).unwrap_or(1.0)
}

/// Persists the interface scale so it survives restarts; a failed save shows one toast per failure streak.
pub fn write_scale(zoom: f32) {
    static FAILING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    save_result(&FAILING, "Interface scale", write_scale_in(&scale_file(), zoom));
}

fn write_scale_in(file: &std::path::Path, zoom: f32) -> Result<(), String> {
    let clamped = zoom.clamp(0.9, 2.0);
    dawsu_foundation::safe_write::write_new(file, format!("{clamped:.2}").as_bytes()).map_err(|e| e.to_string())
}

/// Toasts a save error once, until a later save of the same thing works again.
pub(crate) fn save_result(failing: &std::sync::atomic::AtomicBool, what: &str, result: Result<(), String>) {
    let failed = result.is_err();
    if failing.swap(failed, std::sync::atomic::Ordering::Relaxed) != failed
        && let Err(error) = result
    {
        // What the user keeps: the change still applies now, it is only not kept for next time.
        toast("error", &format!("{what} not saved"), format!("{error}\nThe change applies now but is lost when dawsu! restarts."));
    }
}

/// Set when a footer reset asks its question, so Cancel takes keyboard focus once.
fn confirm_focus() -> egui::Id {
    egui::Id::unique("prefs-confirm-focus")
}

/// Applies `config` at once and saves it; a failed save shows one toast per failure streak.
fn save_colours(ctx: &egui::Context, app: &Application, config: &crate::schemes::ColorConfig) {
    static FAILING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    save_result(&FAILING, "Colors", crate::schemes::apply_in(ctx, app.data_root(), config));
}
pub(crate) const TABS: [(&str, &str); 8] = [
    ("general", "General"),
    ("folders", "Folders"),
    ("audio", "Audio output"),
    ("view", "Editor view"),
    ("colours", "Colors"),
    ("shortcuts", "Shortcuts"),
    ("midi", "MIDI Input & VST3"),
    ("updates", "Updates"),
];

/// Normalises a tab id passed to `Prefs::show_tab` (`"vst3"` maps to `"midi"`, unknown falls back to `"general"`).
pub fn normalize_tab(tab: &'static str) -> &'static str {
    let id = if tab == "vst3" { "midi" } else { tab };
    if TABS.iter().any(|(known, _)| *known == id) { id } else { "general" }
}

/// Index in `ports` matching the persisted MIDI input port name, if connected.
pub fn selected_midi_port_index(saved: Option<&str>, ports: &[String]) -> Option<usize> {
    let wanted = saved.map(str::trim).filter(|s| !s.is_empty())?;
    ports.iter().position(|p| p == wanted)
}

pub fn midi_port_label(saved: Option<&str>, ports: &[String]) -> String {
    if let Some(idx) = selected_midi_port_index(saved, ports) {
        return ports[idx].clone();
    }
    if let Some(wanted) = saved.map(str::trim).filter(|s| !s.is_empty()) {
        return format!("{wanted} (not connected)");
    }
    "First available port".into()
}

/// `bufferError`: MME and DirectSound need at least 10 ms, WASAPI and ASIO 2 ms; empty is the
/// device's default.
pub fn buffer_error(backend: &str, buffer: &str) -> String {
    if buffer.is_empty() {
        return String::new();
    }
    let min = if backend == "mme" || backend == "direct_sound" { 10.0 } else { 2.0 };
    let ms = js_number(buffer);
    if ms.fract() == 0.0 && ms >= min && ms <= 500.0 { String::new() } else { format!("Buffer must be between {min} and 500 ms.") }
}

pub fn asio_driver_missing(backend: &str, device: &str) -> bool {
    backend == "asio" && device.trim().is_empty()
}

/// `canApply`: an apply error is not an input, so it never turns Apply off.
pub fn can_apply(locked: bool, load_error: &str, backend: &str, device: &str, buffer: &str) -> bool {
    !locked && load_error.is_empty() && buffer_error(backend, buffer).is_empty() && !asio_driver_missing(backend, device)
}

pub struct Prefs {
    pub open: bool,
    map_scope: bool,
    pub(crate) tab: &'static str,
    audio: Option<AudioOutputSettingsSnapshot>,
    backend: Option<OutputBackend>,
    device: String,
    buffer: String,
    apply_error: String,
    query: String,
    /// The shortcut waiting for its new keys.
    pub capturing: Option<String>,
    shortcut_edit: shortcuts::ShortcutEdit,
    /// The VST3 scan running from this tab, its report or error, and the SoundFont tested.
    scanning: bool,
    scan: Option<Result<serde_json::Value, String>>,
    soundfont: Option<Result<serde_json::Value, String>>,
    /// MIDI input ports read when opening the MIDI Input & VST3 tab or pressing Refresh.
    midi_ports: Option<Vec<String>>,
    midi_error: String,
    /// The colour choice and the Colours row whose sliders are open.
    colours: crate::schemes::ColorConfig,
    colours_loaded: bool,
    colour_row: Option<&'static str>,
    /// The footer reset ("shortcuts" or "colours") waiting for its confirm.
    confirm_reset: Option<&'static str>,
    /// Background GitHub Releases update check / download channels and results.
    update_check_rx: Option<std::sync::mpsc::Receiver<Result<crate::updater::UpdateCheckResult, String>>>,
    update_check: Option<Result<crate::updater::UpdateCheckResult, String>>,
    update_check_silent: bool,
    update_dl_rx: Option<std::sync::mpsc::Receiver<Result<crate::updater::VerifiedDownload, String>>>,
    update_dl: Option<Result<crate::updater::VerifiedDownload, String>>,
    pub(crate) update_armed: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            open: false,
            map_scope: false,
            tab: "general",
            audio: None,
            backend: None,
            device: String::new(),
            buffer: String::new(),
            apply_error: String::new(),
            query: String::new(),
            capturing: None,
            shortcut_edit: Default::default(),
            scanning: false,
            scan: None,
            soundfont: None,
            midi_ports: None,
            midi_error: String::new(),
            colours: crate::schemes::ColorConfig::default(),
            colours_loaded: false,
            colour_row: None,
            confirm_reset: None,
            update_check_rx: None,
            update_check: None,
            update_check_silent: false,
            update_dl_rx: None,
            update_dl: None,
            update_armed: false,
        }
    }
}

impl Prefs {
    pub fn show(&mut self) {
        // A scan goes on while Preferences is closed.
        let scanning = self.scanning;
        let scan = self.scan.take().filter(|_| scanning);
        let update_check_rx = self.update_check_rx.take();
        let update_check = self.update_check.take();
        let update_check_silent = self.update_check_silent;
        let update_dl_rx = self.update_dl_rx.take();
        let update_dl = self.update_dl.take();
        let update_armed = self.update_armed;
        *self = Prefs {
            open: true,
            colours_loaded: false,
            scanning,
            scan,
            update_check_rx,
            update_check,
            update_check_silent,
            update_dl_rx,
            update_dl,
            update_armed,
            ..Prefs::default()
        };
    }

    /// Opens on `tab` (the start screen's Folders…, Audio and Shortcuts steps, or View › View settings…).
    pub fn show_tab(&mut self, tab: &'static str) {
        self.show();
        self.tab = normalize_tab(tab);
    }

    pub(crate) fn start_update_check(&mut self, update_state: &std::sync::Arc<crate::updater::StagedUpdate>, silent: bool) {
        if self.update_check_rx.is_some() || self.update_dl_rx.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let shared = std::sync::Arc::clone(update_state);
        self.update_check_rx = Some(rx);
        self.update_check_silent = silent;
        if !silent {
            self.forget_update(update_state);
        }
        std::thread::spawn(move || {
            let out = crate::updater::check_latest_release_parsed().map(|(res, parsed)| {
                shared.record_release(parsed);
                res
            });
            let _ = tx.send(out);
        });
    }

    /// A check by hand starts over: the page shows no downloaded update, and none installs on closing.
    fn forget_update(&mut self, update_state: &crate::updater::StagedUpdate) {
        update_state.clear();
        self.update_dl = None;
        self.update_armed = false;
    }

    pub(crate) fn poll_updates(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.update_check_rx
            && let Ok(res) = rx.try_recv()
        {
            let silent = self.update_check_silent;
            self.update_check_silent = false;
            self.update_check_rx = None;
            if silent {
                if let Ok(info) = res {
                    if info.update_available {
                        toast("info", &format!("Update available: v{}", info.latest_version), "Open Preferences › Updates to get it.".into());
                    }
                    self.update_check = Some(Ok(info));
                }
            } else {
                self.update_check = Some(res);
            }
        }
        if let Some(rx) = &self.update_dl_rx
            && let Ok(res) = rx.try_recv()
        {
            self.update_dl = Some(res);
            self.update_dl_rx = None;
        }
        if self.update_check_rx.is_some() || self.update_dl_rx.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
    }
}

pub(crate) fn open_folder(app: &mut Application, folder: Folder) {
    let resolved = folder.resolve(app.document().map(|d| d.path.as_path()), app.preferences().hitsound_library.as_deref(), &dawsu_application::data_folder());
    #[cfg(test)]
    if let Err(error) = resolved {
        app.set_error(Some(error));
    }
    #[cfg(not(test))]
    if let Err(error) = resolved.and_then(|path| folder.open(&path)) {
        app.set_error(Some(error));
    }
}

fn pick_preset(app: &mut Application, preset: &str) {
    app.choose_key_preset(preset);
    let body = if preset == "osu!" { "Switched to osu! editor controls." } else { "Switched to DAW-like keys." };
    toast("success", "Controls updated", body.into());
}

fn toast(tone: &'static str, title: &str, body: String) {
    crate::toasts::show(crate::toasts::Input { tone, title: title.into(), body, ..Default::default() });
}

fn caption(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).small().color(crate::theme::palette().secondary));
}

/// The privacy note on GitHub (`PRIVACY.md` at the repository root).
const PRIVACY_URL: &str = "https://github.com/YogeGod/dawsu-rs/blob/main/PRIVACY.md";

/// One line under the update switch: the only network use, and a link to the privacy note.
/// Returns true when the link was clicked.
fn privacy_note(ui: &mut egui::Ui) -> bool {
    ui.horizontal_wrapped(|ui| {
        caption(ui, "No telemetry. dawsu! only goes online for update checks, the + Stem model and free SoundFonts.");
        ui.add_space(4.0);
        ui.link(RichText::new("Privacy note").small()).on_hover_text(PRIVACY_URL).clicked()
    })
    .inner
}

/// Draws Preferences while it is open. A shortcut being captured takes the next key press.
pub fn window(ctx: &egui::Context, app: &mut Application, state: &mut Prefs, update_state: &std::sync::Arc<crate::updater::StagedUpdate>) {
    // Runs every frame: reads the saved Note colors choice once per data folder.
    crate::event_color::load_note_colors(app.data_root());
    if !state.open {
        return;
    }
    state.poll_updates(ctx);
    let has_doc = app.document().is_some();
    if state.map_scope && has_doc {
        // The shortcuts are not on the map's page.
        state.capturing = None;
    }
    let was_capturing = state.capturing.is_some();
    if let Some(id) = state.capturing.clone() {
        capture(ctx, app, state, &id);
    }
    shortcuts::cancel_question(ctx, state);
    // Esc on an open reset question cancels only the question, not all of Preferences.
    if state.confirm_reset.is_some() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        state.confirm_reset = None;
    }
    let mut open = true;
    let mut spec = crate::chrome::ModalSpec::new("preferences", "Preferences", 880.0);
    spec.max_height = 540.0;
    spec.body_margin = egui::Margin::same(0);
    spec.close_on_escape = !was_capturing && state.capturing.is_none();
    crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.header(|ui| {
            crate::chrome::segmented_tabs(ui, &mut state.map_scope, &[(false, "App", true), (true, "This map", has_doc)]);
        });
        m.body(|ui| {
            let p = crate::theme::palette();
            let body_h = (ui.ctx().content_rect().height() - 180.0).clamp(320.0, 520.0);
            if state.map_scope && has_doc {
                egui::Frame::NONE.inner_margin(egui::Margin::symmetric(28, 22)).show(ui, |ui| {
                    egui::ScrollArea::vertical().max_height(body_h - 44.0).auto_shrink(false).show(ui, |ui| this_map(ui, app));
                });
            } else {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    // Left navigation rail (184 px).
                    let nav_resp = egui::Frame::new().fill(p.canvas).inner_margin(egui::Margin::symmetric(10, 14)).show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(164.0);
                            ui.set_min_height(body_h - 28.0);
                            ui.spacing_mut().item_spacing.y = 4.0;
                            for (id, label) in TABS {
                                if crate::chrome::nav_item(ui, 164.0, state.tab == id, label).clicked() {
                                    state.tab = id;
                                    state.capturing = None;
                                }
                            }
                        });
                    });
                    let nr = nav_resp.response.rect;
                    ui.painter()
                        .line_segment([egui::pos2(nr.right() - 0.5, nr.top()), egui::pos2(nr.right() - 0.5, nr.bottom())], egui::Stroke::new(1.0, p.border));
                    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(28, 22)).show(ui, |ui| {
                        ui.vertical(|ui| {
                            let pane_w = (ui.available_width()).max(300.0);
                            ui.set_width(pane_w);
                            egui::ScrollArea::vertical().id_salt("prefs-body").max_height(body_h - 44.0).auto_shrink(false).show(ui, |ui| {
                                ui.set_width(pane_w - 16.0);
                                ui.spacing_mut().item_spacing.y = 8.0;
                                match state.tab {
                                    "folders" => folders(ui, app),
                                    "audio" => audio(ui, app, state),
                                    "view" => editor_view(ui, app),
                                    "shortcuts" => shortcuts(ui, app, state),
                                    "midi" | "vst3" => midi_and_vst3(ui, app, state),
                                    "updates" => updates(ui, app, state, update_state),
                                    "colours" => {
                                        if !state.colours_loaded {
                                            state.colours = crate::schemes::read_in(app.data_root());
                                            state.colours_loaded = true;
                                        }
                                        if let Some(next) = crate::schemes::tab(ui, &state.colours, &mut state.colour_row, app) {
                                            save_colours(ui.ctx(), app, &next);
                                            state.colours = next;
                                        }
                                    }
                                    _ => general(ui, app),
                                }
                            });
                        });
                    });
                });
            }
        });
        let mut close_now = false;
        m.footer(|ui| {
            // One reset per tab; the ones that wipe custom work ask first.
            if state.map_scope || state.confirm_reset.is_some_and(|tab| tab != state.tab) {
                state.confirm_reset = None;
            }
            let reset = match (state.map_scope, state.tab) {
                (false, "general") => Some(("Reset scale to 100%", None)),
                (false, "shortcuts") => Some(("Reset all", Some(("Reset every shortcut and the wheel to the preset?", "Reset all shortcuts")))),
                // Only a user with custom color rows loses them; the others only leave their scheme.
                (false, "colours") if state.colours.rows.is_empty() => {
                    Some(("Defaults", Some(("Switch back to the Obsidian scheme?", "Restore default colors"))))
                }
                (false, "colours") => Some(("Defaults", Some(("Discard your custom colors and restore Obsidian?", "Restore default colors")))),
                _ => None,
            };
            if let (Some((_, Some((question, confirm)))), Some(_)) = (reset, state.confirm_reset) {
                ui.label(RichText::new(question).color(crate::theme::palette().secondary));
                let cancel = crate::chrome::secondary_button(ui, "Cancel", true);
                // Keyboard focus starts on the safe choice when the question opens.
                if ui.ctx().data_mut(|d| d.remove_temp::<bool>(confirm_focus())).is_some() {
                    cancel.request_focus();
                }
                if cancel.clicked() {
                    state.confirm_reset = None;
                } else if crate::chrome::danger_button(ui, confirm, true, true).clicked() {
                    state.confirm_reset = None;
                    if state.tab == "colours" {
                        state.colour_row = None;
                        state.colours = crate::schemes::ColorConfig::default();
                        state.colours_loaded = true;
                        save_colours(ui.ctx(), app, &state.colours);
                    } else {
                        app.reset_shortcuts();
                    }
                }
            } else if let Some((label, confirm)) = reset
                && crate::chrome::secondary_button(ui, label, true).clicked()
            {
                if confirm.is_some() {
                    state.confirm_reset = Some(state.tab);
                    ui.ctx().data_mut(|d| d.insert_temp(confirm_focus(), true));
                } else {
                    ui.ctx().set_zoom_factor(1.0);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::chrome::secondary_button(ui, "Close", true).clicked() {
                    close_now = true;
                }
            });
        });
        if close_now {
            m.close();
        }
    });
    if !open {
        state.open = false;
        state.capturing = None;
        state.confirm_reset = None;
    }
}

fn updates(ui: &mut egui::Ui, app: &mut Application, state: &mut Prefs, update_state: &std::sync::Arc<crate::updater::StagedUpdate>) {
    let p = crate::theme::palette();
    ui.label(RichText::new(format!("dawsu! v{}", crate::updater::CURRENT_VERSION)).strong());
    let install_kind = if crate::updater::is_installed_copy() { "Installed copy" } else { "Portable build" };
    let source = if cfg!(windows) { "Updates are downloaded from GitHub Releases and verified with SHA-256." } else { "New versions are on GitHub Releases." };
    caption(ui, &format!("{install_kind} · {source}"));
    ui.add_space(6.0);
    let mut auto = app.preferences().auto_check_updates;
    if crate::chrome::switch_row(ui, &mut auto, "Check for updates automatically", true).changed() {
        app.set_auto_check_updates(auto);
    }
    if let Some(Err(error)) = privacy_note(ui).then(|| dawsu_application::folders::open_external_url(PRIVACY_URL)) {
        app.set_error(Some(error));
    }
    ui.add_space(8.0);
    let checking = state.update_check_rx.is_some();
    let downloading = state.update_dl_rx.is_some();
    ui.horizontal(|ui| {
        if crate::controls::add_enabled(ui, !checking && !downloading, egui::Button::new(if checking { "Checking…" } else { "Check for updates" })).clicked()
        {
            state.start_update_check(update_state, false);
        }
        if ui.button("Open crash logs folder").clicked() {
            open_folder(app, Folder::CrashLogs);
        }
    });
    ui.add_space(8.0);
    if let Some(res) = state.update_check.clone() {
        match res {
            Err(err) => {
                ui.label(RichText::new(err).color(p.error));
            }
            Ok(info) if !info.update_available => {
                ui.label(RichText::new(format!("You are up to date (latest: v{}).", info.latest_version)).color(p.play));
            }
            Ok(info) => {
                ui.label(RichText::new(format!("Update available: v{}", info.latest_version)).strong().color(crate::schemes::text_on(p.accent, p.panel)));
                if !info.notes.trim().is_empty() {
                    egui::Frame::new().fill(p.chrome).corner_radius(crate::theme::RADIUS_SMALL).inner_margin(8).show(ui, |ui| {
                        let preview: String = info.notes.chars().take(400).collect();
                        ui.label(RichText::new(preview).small().color(p.secondary));
                    });
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if cfg!(windows)
                        && crate::controls::add_enabled(
                            ui,
                            !downloading && !state.update_armed,
                            egui::Button::new(if downloading { "Downloading & verifying…" } else { "Download & verify update" }),
                        )
                        .clicked()
                        && let Some(release) = update_state.last_release()
                    {
                        let (tx, rx) = std::sync::mpsc::channel();
                        let shared = std::sync::Arc::clone(update_state);
                        let data_root = dawsu_application::data_folder();
                        state.update_dl_rx = Some(rx);
                        std::thread::spawn(move || {
                            let out = crate::updater::download_and_verify_release(&data_root, &release).map(|(_, dl)| {
                                shared.record_download(dl.clone());
                                dl
                            });
                            let _ = tx.send(out);
                        });
                    }
                    if !info.release_url.is_empty() && ui.button("Open release page").clicked() {
                        let _ = dawsu_application::folders::open_external_url(&info.release_url);
                    }
                });
            }
        }
    }
    if let Some(dl) = state.update_dl.clone() {
        ui.add_space(6.0);
        match dl {
            Err(err) => {
                ui.label(RichText::new(err).color(p.error));
            }
            Ok(verified) => {
                ui.label(RichText::new(format!("Verified v{} (SHA-256 OK).", verified.version)).color(p.play));
                ui.horizontal(|ui| {
                    if crate::controls::add_enabled(ui, !state.update_armed, egui::Button::new("Install when closing")).clicked() {
                        match update_state.arm_verified_download(&dawsu_application::data_folder()) {
                            Ok(_) => {
                                state.update_armed = true;
                                crate::toasts::show(crate::toasts::Input {
                                    tone: "success",
                                    title: "Update armed".into(),
                                    body: "The update will install when you close dawsu!".into(),
                                    ..Default::default()
                                });
                            }
                            Err(err) => {
                                crate::toasts::show(crate::toasts::Input {
                                    tone: "error",
                                    title: "Could not arm update".into(),
                                    body: err,
                                    ..Default::default()
                                });
                            }
                        }
                    }
                    if ui.button("Install & quit now").clicked() {
                        if !state.update_armed {
                            if let Err(err) = update_state.arm_verified_download(&dawsu_application::data_folder()) {
                                crate::toasts::show(crate::toasts::Input {
                                    tone: "error",
                                    title: "Could not arm update".into(),
                                    body: err,
                                    ..Default::default()
                                });
                                return;
                            }
                            state.update_armed = true;
                        }
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            }
        }
    }
}

/// `scanSummary`: what a VST3 scan found, in one line.
pub fn scan_summary(plugins: usize, instruments: usize, skipped: usize) -> String {
    let plural = |n: usize, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
    if plugins == 0 {
        let unread = if skipped > 0 { format!(" {} could not be read.", plural(skipped, "file")) } else { String::new() };
        return format!("No VST3 plug-ins found. Install one in the system VST3 folder, then scan again.{unread}");
    }
    format!(
        "Found {} ({}){}",
        plural(plugins, "plug-in"),
        plural(instruments, "instrument"),
        if skipped > 0 { format!(", {skipped} skipped.") } else { ".".into() }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scan_summary_equals_the_recorded_js() {
        let cases: serde_json::Value = serde_json::from_str(include_str!("cases/scan-summary.json")).unwrap();
        for x in cases.as_array().unwrap() {
            let n = |i: usize| x[i].as_u64().unwrap() as usize;
            assert_eq!(scan_summary(n(0), n(1), n(2)), x[3].as_str().unwrap(), "{x}");
        }
    }

    #[test]
    fn the_audio_checks_equal_the_recorded_js() {
        let cases: serde_json::Value = serde_json::from_str(include_str!("cases/audio-prefs.json")).unwrap();
        for x in cases.as_array().unwrap() {
            let s = |i: usize| x[i].as_str().unwrap();
            assert_eq!(buffer_error(s(0), s(1)), s(5), "{x}");
            assert_eq!(asio_driver_missing(s(0), s(2)), x[6].as_bool().unwrap(), "{x}");
            assert_eq!(can_apply(x[3].as_bool().unwrap(), s(4), s(0), s(2), s(1)), x[7].as_bool().unwrap(), "{x}");
        }
    }

    #[test]
    fn tab_normalization_covers_view_and_midi_aliases() {
        assert_eq!(normalize_tab("view"), "view");
        assert_eq!(normalize_tab("midi"), "midi");
        assert_eq!(normalize_tab("vst3"), "midi");
        assert_eq!(normalize_tab("unknown"), "general");
        assert!(TABS.iter().any(|(id, label)| *id == "view" && *label == "Editor view"));
        assert!(TABS.iter().any(|(id, label)| *id == "midi" && *label == "MIDI Input & VST3"));
    }

    #[test]
    fn midi_port_selection_matches_connected_or_reports_disconnected() {
        let ports = vec!["Launchpad Mini".to_string(), "Roland TD-17".to_string()];
        assert_eq!(selected_midi_port_index(None, &ports), None);
        assert_eq!(selected_midi_port_index(Some(""), &ports), None);
        assert_eq!(selected_midi_port_index(Some("Roland TD-17"), &ports), Some(1));
        assert_eq!(selected_midi_port_index(Some("Missing Pad"), &ports), None);
        assert_eq!(midi_port_label(None, &ports), "First available port");
        assert_eq!(midi_port_label(Some("Launchpad Mini"), &ports), "Launchpad Mini");
        assert_eq!(midi_port_label(Some("Missing Pad"), &ports), "Missing Pad (not connected)");
    }

    #[test]
    fn midi_input_port_persists_in_application_preferences() {
        let scratch = dawsu_test_support::Scratch::new("native-prefs-midi-port");
        let data = scratch.path("data");
        {
            let mut app = Application::with_data_root(data.clone());
            assert_eq!(app.preferences().midi_input_port, None);
            app.set_midi_input_port(Some("Roland TD-17".into()));
            assert_eq!(app.preferences().midi_input_port.as_deref(), Some("Roland TD-17"));
        }
        let reloaded = Application::with_data_root(data);
        assert_eq!(reloaded.preferences().midi_input_port.as_deref(), Some("Roland TD-17"));
    }

    mod kittest {
        use crate::Native;
        use crate::smoke_tests::{build_harness, copy_synthetic_multi_diff, open_copied_map, palette_lock};
        use dawsu_test_support::Scratch;
        use eframe::egui;
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable;

        fn click(harness: &mut Harness<'_, Native>, label: &str) {
            harness.get_by_label(label).click();
            harness.run_steps(3);
        }

        fn keys(harness: &Harness<'_, Native>) -> Vec<(String, Vec<String>)> {
            harness.state().app.shortcuts().into_iter().map(|(id, _, keys)| (id.to_string(), keys.iter().map(|k| k.to_string()).collect())).collect()
        }

        /// Rebinds the first shortcut to F7 through the capture, as a user does.
        fn rebind_first(harness: &mut Harness<'_, Native>) {
            let id = harness.state().app.shortcuts().first().map(|(id, _, _)| id.to_string()).expect("a shortcut");
            harness.state_mut().prefs.capturing = Some(id);
            harness.run_steps(2);
            harness.key_press(egui::Key::F7);
            harness.run_steps(3);
        }

        #[test]
        fn the_updates_tab_links_the_privacy_note() {
            let _palette = palette_lock();
            let scratch = Scratch::new("prefs-privacy-link");
            let mut harness = build_harness(&scratch);
            harness.state_mut().prefs.show_tab("updates");
            harness.run_steps(3);
            assert!(harness.query_by_label("Check for updates automatically").is_some(), "the update switch");
            assert!(harness.query_by_label("Privacy note").is_some(), "the privacy link sits under the update switch");
            let summary = "No telemetry. dawsu! only goes online for update checks, the + Stem model and free SoundFonts.";
            assert!(harness.query_by_label(summary).is_some(), "the three cases of PRIVACY.md in one line");
            assert!(super::super::PRIVACY_URL.ends_with("/PRIVACY.md"));
        }

        #[test]
        fn only_windows_offers_to_download_an_update() {
            let _palette = palette_lock();
            let scratch = Scratch::new("prefs-update-button");
            let mut harness = build_harness(&scratch);
            harness.state_mut().prefs.show_tab("updates");
            harness.state_mut().prefs.update_check = Some(Ok(crate::updater::UpdateCheckResult {
                current_version: "2.5.0-beta.1".into(),
                latest_version: "9.0.0".into(),
                update_available: true,
                is_installed: false,
                release_url: "https://github.com/YogeGod/dawsu-rs/releases/tag/v9.0.0".into(),
                notes: String::new(),
                installer_url: None,
                installer_name: None,
                portable_url: None,
                sha256sums_url: None,
            }));
            harness.run_steps(3);
            assert!(harness.query_by_label("Open release page").is_some());
            assert_eq!(harness.query_by_label("Download & verify update").is_some(), cfg!(windows));
        }

        #[test]
        fn resetting_all_shortcuts_asks_first() {
            let _palette = palette_lock();
            let scratch = Scratch::new("prefs-reset-shortcuts");
            let mut harness = build_harness(&scratch);
            harness.state_mut().prefs.show_tab("shortcuts");
            harness.run_steps(3);
            let defaults = keys(&harness);
            rebind_first(&mut harness);
            let custom = keys(&harness);
            assert_ne!(custom, defaults, "the capture rebinds a shortcut");
            assert_eq!(harness.query_all_by_label("Reset all").count(), 1, "one reset on the Shortcuts tab");

            click(&mut harness, "Reset all");
            assert_eq!(keys(&harness), custom, "the reset button alone changes nothing");
            assert!(harness.query_by_label("Reset every shortcut and the wheel to the preset?").is_some(), "it asks first");
            assert!(harness.get_by_label("Cancel").is_focused(), "keyboard focus starts on Cancel");
            click(&mut harness, "Cancel");
            assert_eq!(keys(&harness), custom, "Cancel keeps the shortcuts");
            assert!(harness.query_by_label("Reset all shortcuts").is_none());

            click(&mut harness, "Reset all");
            click(&mut harness, "Reset all shortcuts");
            assert_eq!(keys(&harness), defaults, "the confirm resets every shortcut");
        }

        #[test]
        fn restoring_default_colors_asks_first() {
            let _palette = palette_lock();
            let scratch = Scratch::new("prefs-reset-colors");
            let mut harness = build_harness(&scratch);
            let mut custom = crate::schemes::ColorConfig::default();
            custom.rows.insert("accent".into(), crate::schemes::row_start_hsb(&crate::schemes::COLOR_ROWS[1], &custom.scheme));
            crate::schemes::write_in(harness.state().app.data_root(), &custom).expect("save the custom colors");
            harness.state_mut().prefs.show_tab("colours");
            harness.run_steps(3);
            assert_eq!(harness.state().prefs.colours, custom);

            click(&mut harness, "Defaults");
            assert_eq!(harness.state().prefs.colours, custom, "Defaults alone keeps the custom colors");
            click(&mut harness, "Cancel");
            assert_eq!(harness.state().prefs.colours, custom, "Cancel keeps the custom colors");

            click(&mut harness, "Defaults");
            click(&mut harness, "Restore default colors");
            assert_eq!(harness.state().prefs.colours, crate::schemes::ColorConfig::default());
            assert_eq!(crate::schemes::read_in(harness.state().app.data_root()), crate::schemes::ColorConfig::default(), "the defaults are saved");
        }

        /// R-UX-PREFS-COLORS review: a user with only a built-in scheme is asked about the
        /// scheme, not about custom colors they do not have.
        #[test]
        fn defaults_without_custom_rows_asks_about_the_scheme() {
            let _palette = palette_lock();
            let scratch = Scratch::new("prefs-defaults-scheme-only");
            let mut harness = build_harness(&scratch);
            let slate = crate::schemes::ColorConfig { scheme: "slate".into(), ..Default::default() };
            crate::schemes::write_in(harness.state().app.data_root(), &slate).expect("save the scheme");
            harness.state_mut().prefs.show_tab("colours");
            harness.run_steps(3);
            click(&mut harness, "Defaults");
            assert!(harness.query_by_label("Switch back to the Obsidian scheme?").is_some());
            assert!(harness.query_by_label_contains("custom colors").is_none(), "no custom colors to discard");
            click(&mut harness, "Cancel");
        }

        #[test]
        fn a_key_of_another_command_is_asked_about_and_found_by_pressing_it() {
            let _palette = palette_lock();
            let scratch = Scratch::new("prefs-shortcut-taken");
            let mut harness = build_harness(&scratch);
            harness.state_mut().prefs.show_tab("shortcuts");
            harness.run_steps(3);
            let press = |harness: &mut Harness<'_, Native>, id: &str| {
                harness.state_mut().prefs.capturing = Some(id.into());
                harness.run_steps(2);
                harness.key_press_modifiers(egui::Modifiers { ctrl: true, command: true, ..Default::default() }, egui::Key::Z);
                harness.run_steps(3);
            };
            let has = |harness: &Harness<'_, Native>, id: &str| harness.state().app.keymap().keys_of(id).iter().any(|key| key.to_string() == "Ctrl+Z");
            press(&mut harness, "play");
            assert!(harness.query_by_label_contains("Ctrl+Z belongs to").is_some(), "it says who has the key");
            harness.key_press(egui::Key::Escape);
            harness.run_steps(3);
            assert!(harness.state().prefs.open && has(&harness, "undo") && !has(&harness, "play"), "Escape leaves everything as it is");
            press(&mut harness, "play");
            harness.state_mut().app.change_shortcut("undo", None).unwrap();
            harness.run_steps(3);
            assert!(harness.query_by_label_contains("Ctrl+Z belongs to").is_none(), "nothing to ask once no command has the key");
            harness.state_mut().app.reset_shortcut("undo");
            press(&mut harness, "play");
            // Both are in one long list: scroll there first, as a user does.
            let find_and_click = |harness: &mut Harness<'_, Native>, label: &str| {
                harness.get_by_label(label).scroll_to_me();
                harness.run_steps(24);
                click(harness, label);
            };
            find_and_click(&mut harness, "Use it here");
            assert!(has(&harness, "play") && !has(&harness, "undo"));
            press(&mut harness, "undo");
            harness.state_mut().app.reset_shortcut("undo");
            harness.run_steps(3);
            assert!(harness.query_by_label_contains("Ctrl+Z belongs to").is_none(), "Reset gave it back, so nothing is asked about its own key");
            press(&mut harness, "play");
            find_and_click(&mut harness, "Use it here");

            find_and_click(&mut harness, "Find by key");
            harness.key_press_modifiers(egui::Modifiers { ctrl: true, command: true, ..Default::default() }, egui::Key::Z);
            harness.run_steps(3);
            assert_eq!(harness.query_all_by_label("+ Add key").count(), 1, "only the command that has the key");
            click(&mut harness, "Reset");
            assert!(!has(&harness, "play"), "one command goes back to its preset keys");
            assert!(harness.query_by_label("No command has Ctrl+Z").is_some());
        }

        #[test]
        fn a_search_with_no_match_says_so() {
            let _palette = palette_lock();
            let scratch = Scratch::new("prefs-shortcut-search");
            let mut harness = build_harness(&scratch);
            harness.state_mut().prefs.show_tab("shortcuts");
            harness.state_mut().prefs.query = "zzqxv-no-such-command".into();
            harness.run_steps(3);
            assert!(harness.query_by_label("No matching commands").is_some());
        }

        #[test]
        fn a_failed_color_save_is_a_toast() {
            let _palette = palette_lock();
            let scratch = Scratch::new("prefs-colors-save-error");
            let mut harness = build_harness(&scratch);
            // A folder where the file goes makes every save fail.
            std::fs::create_dir_all(harness.state().app.data_root().join("colour-scheme.json")).unwrap();
            harness.state_mut().prefs.show_tab("colours");
            harness.run_steps(3);
            click(&mut harness, "Defaults");
            click(&mut harness, "Restore default colors");
            harness.run_steps(3);
            assert!(harness.query_by_label_contains("Colors not saved").is_some(), "the failed save shows a toast");
        }

        #[test]
        fn a_failed_scale_save_is_an_error() {
            let scratch = Scratch::new("prefs-scale-save-error");
            let target = scratch.path("ui-scale.txt");
            std::fs::create_dir_all(&target).unwrap();
            assert!(super::super::write_scale_in(&target, 1.25).is_err());
            let ok = scratch.path("ok-scale.txt");
            super::super::write_scale_in(&ok, 1.25).unwrap();
            assert_eq!(std::fs::read_to_string(ok).unwrap(), "1.25");
        }

        #[test]
        fn a_key_after_changing_to_this_map_is_no_shortcut() {
            let _palette = palette_lock();
            let scratch = Scratch::new("prefs-capture-this-map");
            let (source, _) = copy_synthetic_multi_diff(&scratch);
            let mut harness = build_harness(&scratch);
            open_copied_map(&mut harness, source);
            harness.state_mut().prefs.show_tab("shortcuts");
            harness.state_mut().prefs.query = "undo".into();
            harness.run_steps(3);
            harness.query_all_by_label("+ Add key").next().expect("a command").click();
            harness.run_steps(3);
            assert!(harness.state().prefs.capturing.is_some(), "it waits for a key");
            click(&mut harness, "This map");
            harness.key_press(egui::Key::F7);
            harness.run_steps(3);
            let with_f7: Vec<String> = keys(&harness).into_iter().filter(|(_, keys)| keys.iter().any(|key| key == "F7")).map(|(id, _)| id).collect();
            assert!(with_f7.is_empty(), "F7 became a shortcut of {with_f7:?} behind the map's page");
        }

        #[test]
        fn a_running_vst3_scan_is_still_there_after_reopening() {
            let _palette = palette_lock();
            let scratch = Scratch::new("prefs-scan-reopen");
            let mut harness = build_harness(&scratch);
            harness.state_mut().prefs.scanning = true;
            harness.state_mut().prefs.open = false;
            harness.state_mut().prefs.show_tab("midi");
            assert!(harness.state().prefs.scanning, "Preferences forgot the scan that still runs");
            harness.run_steps(3);
            assert!(!harness.state().prefs.scanning && harness.state().prefs.scan.is_some(), "the answer ends the scan and shows");
        }

        #[test]
        fn checking_for_updates_by_hand_takes_back_install_when_closing() {
            use crate::updater::{StagedUpdate, UpdatePackageKind, VerifiedDownload};
            let scratch = Scratch::new("prefs-check-disarms");
            std::fs::create_dir_all(scratch.path("updates")).unwrap();
            let path = scratch.path("updates").join("dawsu-setup-test.exe");
            std::fs::write(&path, b"test").unwrap();
            let update = StagedUpdate::default();
            update.record_download(VerifiedDownload { version: "9.9.9".into(), path, expected_sha256: String::new(), kind: UpdatePackageKind::Installer });
            update.arm_verified_download(scratch.dir()).expect("the update waits for closing");
            let mut prefs = crate::prefs::Prefs { update_armed: true, ..Default::default() };
            prefs.forget_update(&update);
            assert!(!prefs.update_armed, "the page shows no update");
            assert!(update.take_armed().is_none(), "the page shows no update, but closing dawsu! still installs it");
        }
    }
}
