//! Lane headers as a lane selection (P2-04 S1): Click, Ctrl/Cmd-click and Shift-click on a lane's
//! number strip or name pick lanes (`Application::select_lane`); selected lanes get an outline,
//! the active lane keeps its lit fill, so the two stay distinguishable.

use crate::lanes::HeaderRow;
use crate::timeline::Lanes;
use dawsu_application::Application;
use dawsu_application::lane_selection::LaneClick;
use eframe::egui::{self, Painter, Rect, Stroke, StrokeKind};

/// The click kind from the modifiers held now: Shift spans, Ctrl/Cmd toggles, else plain.
pub fn click_of(ui: &egui::Ui) -> LaneClick {
    ui.input(|i| {
        if i.modifiers.shift {
            LaneClick::Range
        } else if i.modifiers.command || i.modifiers.ctrl {
            LaneClick::Toggle
        } else {
            LaneClick::Plain
        }
    })
}

/// Every shown lane (scene rows) in header order, which Shift-click spans.
pub fn shown_rows(lanes: &Lanes) -> Vec<usize> {
    lanes
        .header
        .iter()
        .filter_map(|h| match h {
            HeaderRow::Lane(i) => lanes.rows.get(*i).map(|row| row.members.clone()),
            _ => None,
        })
        .flatten()
        .collect()
}

/// The drum map rows the lanes at scene `rows` belong to, in the Drums view's order.
pub fn drum_rows_of(scene: Option<&dawsu_application::view::SceneSnapshot>, rows: &[usize]) -> Vec<usize> {
    let drums = scene.into_iter().flat_map(|s| s.drum_rows.iter().flatten());
    drums.filter(|d| d.row.into_iter().chain(d.rows.iter().copied()).any(|r| rows.contains(&r))).filter_map(|d| d.drum_row_index).collect()
}

/// The selected lanes as scene rows (one pass per frame over the composer's lanes).
pub fn selected_rows(app: &Application) -> Vec<usize> {
    let Some(doc) = app.document() else { return Vec::new() };
    let picked = app.selected_lanes();
    doc.composer.lanes.iter().enumerate().filter(|(_, lane)| picked.contains(lane)).map(|(row, _)| row).collect()
}

/// The colour keys of every selected lane's row, for a colour change on a selected header.
pub fn picked_colour_keys(lanes: &Lanes, picked: &[usize]) -> Vec<String> {
    lanes.rows.iter().filter(|row| row.members.iter().any(|m| picked.contains(m))).flat_map(|row| row.member_colour_keys.clone()).collect()
}

/// A bulk remove waiting for its confirm: the map, the lanes, the history version shown, and the
/// summary the dialog shows (lanes, hits, and the lanes that will be skipped with why).
pub struct BulkDelete {
    pub map: std::path::PathBuf,
    pub lanes: Vec<dawsu_foundation::SampleIdentity>,
    pub revision: u64,
    pub lane_count: usize,
    pub hit_count: usize,
    pub skipped: Vec<String>,
    /// The names of the lanes that will go, as their headers show them.
    pub names: Vec<String>,
}

/// `count` with `one` or `many` after it: "1 lane", "2 lanes".
fn counted(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// The lane names as the headers show them (a mapper's rename included), by composer lane; a lane
/// without a header row of its own falls back to its scene name.
fn header_names(app: &Application) -> Vec<(dawsu_foundation::SampleIdentity, String)> {
    let (Some(doc), Some(scene)) = (app.document(), dawsu_application::view::snapshot_scene(app, true)) else { return Vec::new() };
    let rows = crate::timeline::lanes_with(&scene, &crate::popovers::LaneOptions::default()).rows;
    doc.composer
        .lanes
        .iter()
        .enumerate()
        .map(|(scene_row, lane)| {
            let header = rows.iter().find(|r| r.members == [scene_row]).map(|r| r.name.clone());
            let name =
                header.or_else(|| scene.lanes.get(scene_row).map(|l| l.name.clone())).unwrap_or_else(|| dawsu_application::presentation::scene_lane_key(lane));
            (lane.clone(), name)
        })
        .collect()
}

/// A modal is sized on its first frame and centred on the next, so it would show one frame 21 px
/// too low and jump. Re-running its first two frames (egui's discard pass) shows it in place at
/// once, so the Remove button is where it is drawn from the first visible frame.
fn settle_on_open(ctx: &egui::Context) {
    let key = egui::Id::unique("lanes-bulk-delete-settle");
    let frame = ctx.cumulative_frame_nr();
    let (last, shown) = ctx.data(|d| d.get_temp::<(u64, u32)>(key)).unwrap_or((u64::MAX, 0));
    let shown = if last == frame {
        shown
    } else if last.wrapping_add(1) == frame {
        shown + 1
    } else {
        0
    };
    ctx.data_mut(|d| d.insert_temp(key, (frame, shown)));
    if shown < 2 {
        ctx.request_discard("the Remove lanes dialog settles before it shows");
    }
}

impl BulkDelete {
    /// The pending remove for the selected lanes, or `None` without a map.
    pub fn for_selection(app: &Application) -> Option<Self> {
        let doc = app.document()?;
        let lanes = app.selected_lanes();
        let known = header_names(app);
        let name_of = |lane: &dawsu_foundation::SampleIdentity| {
            known.iter().find(|(l, _)| l == lane).map_or_else(|| dawsu_application::presentation::scene_lane_key(lane), |(_, n)| n.clone())
        };
        let (mut lane_count, mut hit_count, mut skipped, mut names) = (0, 0, Vec::new(), Vec::new());
        for lane in &lanes {
            match doc.composer.deletable(lane) {
                Ok(hits) => {
                    (lane_count, hit_count) = (lane_count + 1, hit_count + hits);
                    names.push(name_of(lane));
                }
                Err(why) => skipped.push(format!("{} ({why})", name_of(lane))),
            }
        }
        Some(Self { map: doc.path.clone(), lanes, revision: doc.composer.history.version(), lane_count, hit_count, skipped, names })
    }

    /// The question the dialog asks: the counts in plurals and the lanes by name.
    pub fn question(&self) -> String {
        format!("Remove {} and {}: {}?", counted(self.lane_count, "lane", "lanes"), counted(self.hit_count, "hit", "hits"), self.names.join(", "))
    }

    /// The confirm dialog, a modal as the single-lane Delete lane is; returns true once it is
    /// answered (either way, Escape and the backdrop included).
    pub fn show(&self, ctx: &egui::Context, app: &mut Application) -> bool {
        let p = crate::theme::palette();
        settle_on_open(ctx);
        let (mut yes, mut cancel, mut open) = (false, false, true);
        let spec = crate::chrome::ModalSpec::new("lanes-bulk-delete", "Remove lanes", 420.0);
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                if self.lane_count > 0 {
                    ui.label(egui::RichText::new(self.question()).color(p.text));
                    ui.label(egui::RichText::new("Undo brings them back. The sample files stay in the map folder.").size(12.0).color(p.muted));
                } else {
                    ui.label(egui::RichText::new("None of the selected lanes can be removed.").color(p.text));
                }
                if !self.skipped.is_empty() {
                    ui.label(egui::RichText::new(format!("Kept: {}", self.skipped.join(", "))).size(12.0).color(p.muted));
                }
            });
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::chrome::danger_button(ui, "Remove", true, self.lane_count > 0).clicked() {
                        yes = true;
                    }
                    if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                        cancel = true;
                    }
                });
            });
        });
        if !open && !egui::Popup::is_any_open(ctx) {
            ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        }
        if yes && let Err(error) = app.delete_lanes(&self.map, &self.lanes, self.revision) {
            app.set_error(Some(error));
        }
        yes || cancel || !open
    }
}

/// Applies a header click on a row standing for `members`.
pub fn apply(app: &mut Application, members: &[usize], click: LaneClick, shown: &[usize]) {
    let Some(doc) = app.document() else { return };
    let lanes = &doc.composer.lanes;
    let to_lanes = |rows: &[usize]| rows.iter().filter_map(|&r| lanes.get(r).cloned()).collect::<Vec<_>>();
    let (members, shown) = (to_lanes(members), to_lanes(shown));
    app.select_lane(&members, click, &shown);
}

/// The outline a selected lane's header gets, inside its rect so neighbours stay clean.
pub fn paint_selected(painter: &Painter, header: Rect) {
    painter.rect_stroke(header.shrink(1.0), crate::theme::RADIUS_SMALL, Stroke::new(1.5, crate::theme::palette().accent), StrokeKind::Inside);
}
