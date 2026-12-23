//! Waveform guides; their look is saved, which drums show is per session. All positions are in the same time space as notes.
use super::*;
use dawsu_application::DrumGuidePreferences;
use dawsu_foundation::SongTime;

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Guides {
    bands: u8,
    extend: bool,
    pub(super) width: f32,
    contrast: f32,
    sensitivity: f32,
    colors: [Option<[u8; 3]>; 3],
}

impl Default for Guides {
    fn default() -> Self {
        Self::from_look(Default::default())
    }
}

impl Guides {
    fn from_look(look: DrumGuidePreferences) -> Self {
        let DrumGuidePreferences { extend, width, contrast, sensitivity, colors } = look;
        Self { bands: 7, extend, width, contrast, sensitivity, colors }
    }

    fn look(self) -> DrumGuidePreferences {
        let Self { extend, width, contrast, sensitivity, colors, .. } = self;
        DrumGuidePreferences { extend, width, contrast, sensitivity, colors }
    }

    /// The guide color of `drum` (0 kick, 1 snare, 2 hats).
    pub(crate) fn color(self, drum: usize) -> Color32 {
        self.colors[drum].map_or_else(|| crate::wave::transient_colors()[drum], |[r, g, b]| Color32::from_rgb(r, g, b))
    }

    pub(crate) fn read(ctx: &egui::Context) -> Self {
        ctx.data(|d| d.get_temp(egui::Id::unique("song-guides")).unwrap_or_default())
    }

    pub(crate) fn visible(self, band: usize) -> bool {
        self.bands & (1 << band) != 0
    }

    pub(crate) fn accepts(self, t: &crate::wave::SongTransient) -> bool {
        self.visible(t.drum) && t.strength >= 1. - self.sensitivity
    }

    pub(super) fn span(self, group: &[crate::wave::SongTransient], drum: usize, top: f32, bottom: f32) -> (f32, f32) {
        if group.len() == 2 && group.iter().all(|t| self.accepts(t)) {
            let mid = (top + bottom) * 0.5;
            if drum == 0 { (mid, bottom) } else { (top, mid) }
        } else {
            (top, bottom)
        }
    }

    pub(crate) fn controls(mut self, legend: egui::Response, drum: usize, name: &str, band: &str) {
        let before = self;
        if legend.clicked() {
            let bit = 1 << drum;
            let toggle = legend.ctx.input(|i| i.modifiers.ctrl || i.modifiers.command);
            self.bands = if toggle {
                self.bands ^ bit
            } else if self.bands == bit {
                7
            } else {
                bit
            };
        }
        legend.context_menu(|ui| {
            ui.label("Estimated drum hits");
            for (index, (label, _, _)) in crate::wave::drum_legend().into_iter().enumerate() {
                let mut visible = self.visible(index);
                if crate::chrome::switch_row(ui, &mut visible, label, true).changed() {
                    self.bands ^= 1 << index;
                }
            }
            for (index, (label, _, _)) in crate::wave::drum_legend().into_iter().enumerate() {
                let menu = egui::Button::new((egui::RichText::new("■").color(self.color(index)), format!("{label} color")))
                    .right_text(crate::controls::arrow(crate::controls::Way::Right, crate::theme::palette().text));
                egui::containers::menu::SubMenuButton::from_button(menu).ui(ui, |ui| {
                    let current = self.colors[index].map(|[r, g, b]| format!("#{r:02x}{g:02x}{b:02x}"));
                    if let Some(choice) = crate::color_popover::inline_swatch_grid(ui, ("drum-guide-color", index), current.as_deref(), None) {
                        self.colors[index] = choice.map(|hex| {
                            let color = crate::colour::colour32(&hex, 255);
                            [color.r(), color.g(), color.b()]
                        });
                        ui.close();
                    }
                });
            }
            crate::chrome::switch_row(ui, &mut self.extend, "Extend guides through lanes", true);
            crate::controls::slider(ui, &mut self.width, 1.0..=4.0, |s| s.text("Width"));
            crate::controls::slider(ui, &mut self.contrast, 0.1..=1.0, |s| s.text("Grid contrast"));
            crate::controls::slider(ui, &mut self.sensitivity, 0.0..=1.0, |s| s.text("Sensitivity"));
            if ui.button("Reset drum guides").clicked() {
                self = Self::default();
                ui.close();
            }
        });
        if self != before {
            legend.ctx.data_mut(|d| d.insert_temp(egui::Id::unique("song-guides"), self));
            legend.ctx.request_repaint();
        }
        legend.on_hover_text(format!(
            "{name} estimate from the {band} band. Click to solo or restore all. Ctrl+click to combine. Right-click for guide settings."
        ));
    }
}

/// Loads the saved look once, then saves each change when the mouse button is up.
pub(crate) fn sync(ctx: &egui::Context, app: &mut dawsu_application::Application) {
    let id = egui::Id::unique("song-guides");
    let saved = app.preferences().drum_guides.unwrap_or_default();
    match ctx.data(|d| d.get_temp::<Guides>(id)) {
        None => {
            ctx.data_mut(|d| d.insert_temp(id, Guides::from_look(saved)));
        }
        Some(guides) if guides.look() != saved && !ctx.input(|i| i.pointer.any_down()) => app.set_drum_guides(guides.look()),
        Some(_) => {}
    }
}

pub(crate) fn overlay(
    ui: &egui::Ui,
    app: &dawsu_application::Application,
    view: &crate::timeline::View,
    slot: &WaveMipmapSlot,
    song: Rect,
    lanes: Rect,
    duration: f64,
) {
    let guides = Guides::read(ui.ctx());
    let hover = ui.input(|i| i.pointer.hover_pos()).filter(|pos| song.contains(*pos) && !wave_gain_strip(song).is_some_and(|strip| strip.contains(*pos)));
    if !guides.extend && hover.is_none() {
        return;
    }
    let Some((_, bins, _, mip)) = slot else { return };
    if *bins == 0 || duration <= 0. || view.ms_per_px <= 0. {
        return;
    }
    let (scale, markers) = mip.guide_lines(duration);
    let offset = app.song_offset();
    let time = |t: &crate::wave::SongTransient| (t.bin as f64 + 0.5) * scale + t.correction_ms + offset;
    let x = |t: &crate::wave::SongTransient| song.left() + view.x_of(time(t));
    let first = markers.partition_point(|t| x(t) < song.left() - 48.);
    let mut last = [f32::NEG_INFINITY; 3];
    let mut nearest = None;
    let mut distance = 4.;
    let painter = ui.painter().with_clip_rect(lanes);
    for group in markers[first..].chunk_by(|a, b| a.bin == b.bin) {
        if x(&group[0]) > song.right() {
            break;
        }
        for t in group {
            let at = x(t);

            if !guides.accepts(t) || at - last[t.drum] < crate::wave::TRANSIENT_COOLDOWN_COLS as f32 {
                continue;
            }
            last[t.drum] = at;
            if guides.extend {
                let (top, bottom) = guides.span(group, t.drum, lanes.top(), lanes.bottom());
                painter.vline(at, top..=bottom, Stroke::new(guides.width, guides.color(t.drum).gamma_multiply(guides.contrast)));
            }
            if let Some(pos) = hover
                && (at - pos.x).abs() < distance
            {
                distance = (at - pos.x).abs();
                nearest = Some((pos, t, group));
            }
        }
    }
    if let Some((pos, t, group)) = nearest
        && let Some(doc) = app.document()
    {
        let ms = time(t);
        let grid = doc.composer.tempo.snap(SongTime::from_ms(ms.max(0.)), doc.composer.spacing).ms();
        let name = group.iter().filter(|hit| guides.accepts(hit)).map(|hit| crate::wave::drum_legend()[hit.drum].0).collect::<Vec<_>>().join(" + ");
        egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), ui.scope_id().with("drum-guide"), pos).show(|ui| {
            ui.label(format!("{name} estimate  {ms:.2} ms  ({:+.2} ms from grid)", ms - grid));
        });
    }
}

use std::sync::{Arc, OnceLock, Weak};
type Lines = Arc<(f64, Vec<crate::wave::SongTransient>)>;

#[derive(Clone)]
struct StemJob {
    input: Weak<Vec<WaveBin>>,
    result: Arc<OnceLock<Lines>>,
}

/// Each worker can only fill its own result slot, never the next song's.
pub(super) fn sync_stem(app: &dawsu_application::Application, painter: &Painter, row: Rect, mipmap: &mut WaveMipmap) {
    let ctx = painter.ctx();
    let id = egui::Id::unique("drum-guide-worker");
    let Some((bins, levels)) = app.drum_guide_waveform().filter(|(bins, levels)| !bins.is_empty() && levels.duration_ms > 0.) else {
        mipmap.stem_guides = None;
        ctx.data_mut(|d| d.remove::<StemJob>(id));
        return;
    };
    let input = Arc::downgrade(&bins);
    let job = ctx.data(|d| d.get_temp::<StemJob>(id)).filter(|job| job.input.ptr_eq(&input)).unwrap_or_else(|| {
        let job = StemJob { input, result: Arc::default() };
        ctx.data_mut(|d| d.insert_temp(id, job.clone()));
        let result = Arc::downgrade(&job.result);
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let lines = WaveMipmap::stem_lines(&bins, &levels);
            if let Some(slot) = result.upgrade() {
                let _ = slot.set(Arc::new(lines));
                repaint.request_repaint();
            }
        });
        job
    });
    mipmap.stem_guides = job.result.get().cloned();
    if mipmap.stem_guides.is_none() {
        painter.text(row.left_center(), egui::Align2::LEFT_CENTER, "Analyzing drum guides…", egui::FontId::proportional(11.), crate::theme::palette().text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_guide_look_is_saved_and_comes_back_after_a_restart() {
        let scratch = dawsu_test_support::Scratch::new("drum-guide-sync");
        let start = || (egui::Context::default(), dawsu_application::Application::with_data_root(scratch.path("data")));
        let (ctx, mut app) = start();
        sync(&ctx, &mut app);
        let mine = Guides { width: 3., colors: [None, Some([1, 2, 3]), None], ..Guides::read(&ctx) };
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("song-guides"), mine));
        sync(&ctx, &mut app);
        let (ctx, mut app) = start();
        sync(&ctx, &mut app);
        assert!(Guides::read(&ctx) == mine);
        assert_eq!(mine.color(1), Color32::from_rgb(1, 2, 3));
        assert_eq!(mine.color(0), crate::wave::transient_colors()[0], "a drum without an own color keeps the standard one");
    }
}
