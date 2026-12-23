//! The Listen and Sample columns of Drum Map Setup: hear a drum, and open its sound in the
//! Sample Editor.

use dawsu_application::{
    Application,
    drum_view::{DrumSetupRow, DrumView},
};
use eframe::egui::{self, Align2, CornerRadius, FontId, Pos2, Sense, Stroke};

pub(crate) fn audition_cell(ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView, row: &DrumSetupRow, vst_live: bool) {
    let p = crate::theme::palette();
    let can_aud = vst_live || row.assigned;
    let (ar, a_resp) = ui.allocate_exact_size(egui::vec2(26.0, 22.0), if can_aud { Sense::click() } else { Sense::hover() });
    a_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, can_aud, format!("Audition {}", row.name)));
    let a_fill = if !can_aud {
        p.panel
    } else if a_resp.hovered() {
        p.hover
    } else {
        p.control
    };
    ui.painter().rect(
        ar.shrink2(egui::vec2(3.0, 1.0)),
        CornerRadius::same(crate::theme::RADIUS_SMALL),
        a_fill,
        Stroke::new(1.0, if can_aud { p.border } else { p.grid }),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(ar.center(), Align2::CENTER_CENTER, "▶", FontId::proportional(10.5), if can_aud { p.accent_text_on(p.hover) } else { p.disabled });
    if let Some(vst) = app.drum_vst().filter(|v| vst_live && v.is_enabled())
        && let Some(note) = row.midi_note
    {
        let current = drums.active_map(app).and_then(|map| map.rows.get(row.index));
        let id = ui.scope_id().with(("preview-strength", app.document_generation(), current.map(|r| &r.id), &row.lane_key));
        let default = current.and_then(|r| r.strength).unwrap_or(100);
        let mut velocity: u8 = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(default);
        let bounds = id.with("input");
        let mut range: [u8; 2] = ui.ctx().data(|d| d.get_temp(bounds)).unwrap_or_else(|| current.and_then(|r| r.input_velocity).unwrap_or([1, 127]));
        let mut save = None;
        a_resp.context_menu(|ui| {
            ui.label(format!("{} · MIDI {note}", row.name));
            if crate::controls::slider(ui, &mut velocity, 1..=127, |s| s.text("Preview velocity")).changed() {
                ui.ctx().data_mut(|d| d.insert_temp(id, velocity));
            }
            if ui.button(format!("Preview at {velocity}")).clicked() {
                vst.preview(note, velocity);
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Input velocity");
                ui.add(egui::DragValue::new(&mut range[0]).range(1..=127));
                ui.label("to");
                ui.add(egui::DragValue::new(&mut range[1]).range(1..=127));
            });
            ui.ctx().data_mut(|d| d.insert_temp(bounds, range));
            ui.small("MIDI input keeps the strength you play. Hit volume stays separate.");
            if crate::controls::add_enabled(ui, range[0] <= range[1], egui::Button::new("Use for this row")).clicked() {
                save = Some((Some(velocity), (range != [1, 127]).then_some(range)));
                ui.close();
            }
            if ui.button("Reset strength and range").clicked() {
                save = Some((None, None));
                ui.close();
            }
        });
        if a_resp.on_hover_text(format!("Play MIDI {note} at velocity {velocity}. Right-click for strength and input range.")).clicked() {
            vst.preview(note, velocity);
        }
        if let Some((strength, input)) = save
            && let Some(map) = app.document().map(|d| d.path.clone())
        {
            ui.ctx().data_mut(|d| {
                d.remove::<u8>(id);
                d.remove::<[u8; 2]>(bounds);
            });
            if let Err(error) = drums.set_row_dynamics(app, &map, row.index, strength, input) {
                app.set_error(Some(error));
            }
        }
    } else if a_resp
        .on_hover_text(if row.assigned { "Audition mapped osu! hitsound lane" } else { "Assign a lane or enable a Drum VST3 to audition" })
        .clicked()
    {
        drums.audition_row(app, row.index);
    }
}

/// What the row plays. Returns true when a double-click asks for the Sample Editor.
pub(crate) fn sample_cell(ui: &mut egui::Ui, row: &DrumSetupRow, vst_live: bool, vst_name: Option<&str>, editable: bool) -> bool {
    let p = crate::theme::palette();
    let sample_text = if vst_live {
        vst_name.unwrap_or("Drum VST3").to_string()
    } else if let Some(sample) = &row.sample_label {
        if row.merged_lane_keys.len() > 1 { format!("{sample} (+{})", row.merged_lane_keys.len() - 1) } else { sample.clone() }
    } else {
        "—".to_string()
    };
    let (sr, s_resp) = ui.allocate_exact_size(egui::vec2(118.0, 22.0), if editable { Sense::click() } else { Sense::hover() });
    s_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, editable, format!("Sound of {}", row.name)));
    let mut sjob =
        egui::text::LayoutJob::simple_singleline(sample_text, FontId::proportional(11.5), if row.assigned || vst_live { p.secondary } else { p.disabled });
    sjob.wrap = egui::text::TextWrapping::truncate_at_width(114.0);
    let sgalley = ui.fonts_mut(|f| f.layout_job(sjob));
    ui.painter().galley(Pos2::new(sr.left() + 2.0, sr.center().y - sgalley.size().y * 0.5), sgalley, p.secondary);
    let open = s_resp.double_clicked();
    let mut tip = if editable { vec!["Double-click to edit this sound"] } else { Vec::new() };
    if row.merged_lane_keys.len() > 1 {
        tip.extend(row.merged_lane_keys.iter().map(String::as_str));
    }
    if !tip.is_empty() {
        s_resp.on_hover_text(tip.join("\n"));
    }
    open
}
