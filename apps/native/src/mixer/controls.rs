use super::fader::{fader_in_rect, stereo};
use super::*;

fn caption(ui: &egui::Ui, r: Rect, text: &str, size: f32, color: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), crate::theme::semibold(size), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(r.width().max(1.));
    let g = ui.fonts_mut(|f| f.layout_job(job));
    ui.painter_at(r).galley(r.center() - g.size() * 0.5, g, color);
}

fn button(ui: &mut egui::Ui, r: Rect, id: egui::Id, label: &str, tip: &str, on: bool) -> egui::Response {
    // Retain the 24-point input target around the tighter painted button.
    let target = r.expand2(egui::vec2(0., (24. - r.height()).max(0.) / 2.));
    let resp = ui.interact(target, id, egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, tip));
    let look = Look::now();
    let fx = label.starts_with("FX");
    // A lit M is the accent and a lit S yellow, as on every lane.
    let (lit, lit_ink) = if label == "S" { (look.p.warning, Color32::BLACK) } else { (look.p.accent, look.p.accent_ink) };
    let fill = if on {
        lit
    } else if resp.hovered() {
        look.p.hover
    } else {
        look.p.control
    };
    // The edge shows the button where a scheme has the same grey for buttons and strips.
    let edge = if on { Stroke::NONE } else { Stroke::new(0.85, look.p.major) };
    ui.painter().rect(r, crate::theme::RADIUS_SMALL, fill, edge, egui::StrokeKind::Inside);
    caption(
        ui,
        r,
        label,
        if r.width() < 30. { 10. } else { 11.5 },
        if on {
            lit_ink
        } else if fx && label != "FX" {
            look.accent_text
        } else {
            look.p.text
        },
    );
    if on && fx { resp } else { resp.on_hover_text(tip) }
}

/// An insert dragged from a strip, to copy it to the strip it is dropped on.
#[derive(Clone)]
pub(super) struct FxDrag {
    pub(super) slot_id: String,
    from: egui::Id,
}

/// The height of one insert's button above the fader.
const SLOT_H: f32 = 19.;
/// The shortest fader the insert buttons may leave.
const MIN_FADER: f32 = 90.;

/// A button per insert above the fader: click opens its window, right-click turns it on or off,
/// a drag copies it to the strip it is dropped on. Returns the height they take.
fn insert_buttons(ui: &mut egui::Ui, r: Rect, id: egui::Id, strip: &str, slots: &[FxSlotView], asks: &mut Vec<StripAsk>) -> f32 {
    let room = ((r.height() - MIN_FADER) / SLOT_H).floor().max(0.) as usize;
    let shown = slots.len().min(room);
    let look = Look::now();
    for (i, slot) in slots.iter().take(shown).enumerate() {
        let rect = Rect::from_min_size(r.min + egui::vec2(0., i as f32 * SLOT_H), egui::vec2(r.width(), SLOT_H - 2.));
        let resp = ui.interact(rect, id.with(&slot.slot_id), egui::Sense::click_and_drag());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, !slot.bypassed, format!("{} on {strip}", slot.name)));
        let fill = if resp.hovered() { look.p.hover } else { look.p.control };
        ui.painter().rect(rect, crate::theme::RADIUS_SMALL, fill, Stroke::new(0.85, look.p.major), egui::StrokeKind::Inside);
        let ink = match (slot.available, slot.bypassed) {
            (false, _) => look.p.warning,
            (_, true) => look.dim,
            _ => look.accent_text,
        };
        // More inserts than fit: the last button names how many are left in the FX menu.
        let more = slots.len() - shown;
        let label = if more > 0 && i + 1 == shown { format!("{} +{more}", slot.name) } else { slot.name.clone() };
        caption(ui, rect.shrink2(egui::vec2(3., 0.)), &label, 10., ink);
        if resp.drag_started() {
            resp.dnd_set_drag_payload(FxDrag { slot_id: slot.slot_id.clone(), from: id });
        }
        if resp.dragged()
            && let Some(pos) = ui.input(|input| input.pointer.hover_pos())
        {
            crate::browser::paint_drag_chip(ui.ctx(), id, pos, format!("Copy {}", slot.name));
        }
        if resp.clicked() {
            asks.push(StripAsk::OpenInsert { slot_id: slot.slot_id.clone() });
        }
        if resp.secondary_clicked() {
            asks.push(StripAsk::BypassInsert { slot_id: slot.slot_id.clone(), bypassed: !slot.bypassed });
        }
        let state = if slot.bypassed { "Off" } else { "On" };
        resp.on_hover_text(format!("{} ({state})\nClick to open. Right-click for on or off.\nDrag to another strip to copy it.", slot.name));
    }
    shown as f32 * SLOT_H
}

/// An insert dropped on `area` from another strip; a frame shows where it would go.
fn dropped_insert(ui: &egui::Ui, area: &egui::Response, id: egui::Id) -> Option<StripAsk> {
    let other = |drag: &std::sync::Arc<FxDrag>| drag.from != id;
    if area.dnd_hover_payload::<FxDrag>().is_some_and(|drag| other(&drag)) {
        ui.painter().rect_stroke(area.rect, crate::theme::RADIUS_SMALL, Stroke::new(1.5, Look::now().active.ink), egui::StrokeKind::Inside);
    }
    let drag = area.dnd_release_payload::<FxDrag>().filter(other)?;
    Some(StripAsk::CopyInsert((*drag).clone()))
}

fn fx_button(ui: &mut egui::Ui, r: Rect, id: egui::Id, count: usize, name: &str) -> egui::Response {
    let label = if count > 0 && r.width() >= 30. {
        format!("FX {count}")
    } else if count > 0 {
        "FX•".into()
    } else {
        "FX".into()
    };
    button(ui, r, id, &label, &format!("FX inserts for {name}"), fx_menu::is_open(ui.ctx(), id))
}

/// The narrow shelf shows the two buses, selection (or active lane), and pinned Master.
/// The Mixer tab opens the bank with the full controls without altering desktop sizing.
pub(super) fn mini_mixer(ui: &mut egui::Ui, r: Rect, mixer: &mut Mixer, app: &Application, scene: Option<&SceneSnapshot>, lanes: &Lanes, master: [f64; 2]) {
    let p = ui.painter_at(r);
    let look = Look::now();
    let lane_label = if mixer.keysounds { "Velocity" } else { "Volume" };
    let tab_w = 92_f32.min(r.width() * 0.22);
    let half = (r.height() / 2.).min(29.);
    for (i, label) in ["Mixer", lane_label].into_iter().enumerate() {
        let area = Rect::from_min_size(r.min + egui::vec2(4., i as f32 * half + 2.), egui::vec2(tab_w - 8., (half - 4.).max(1.)));
        let resp = ui.interact(area, ui.scope_id().with(("mini-tab", label)), egui::Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, i == 0, label));
        if resp.clicked() {
            if i == 0 {
                mixer.compact_expanded = true;
            } else {
                mixer.open = false;
            }
        }
        if i == 0 {
            p.rect_filled(area, crate::theme::RADIUS_SMALL, look.lit.0);
            caption(ui, area, "Mixer  ›", 12.5, look.lit.2);
            resp.on_hover_text("Expand mixer");
        } else {
            caption(ui, area, label, 12., look.p.secondary);
        }
    }
    let chosen = lanes
        .rows
        .iter()
        .find(|row| mixer.selected_rows.contains(&row.scene_row))
        .or_else(|| lanes.rows.iter().find(|row| row.members.contains(&app.active_lane())));
    let (_, song, hits) = app.audio_peaks();
    let peak = chosen.filter(|row| app.is_playing() && !row.muted).map_or(0., |row| {
        let gain = scene.and_then(|s| s.lanes.get(row.scene_row)).map_or(1., |l| l.gain);
        estimate_lane_peak(&row.hits_ms, &row.gains, app.visual_position_ms(), gain, f64::from(app.preferences().hitsound_gain))
    });
    let lane = chosen.map_or("Lane", |row| row.name.as_str());
    let width = (r.width() - tab_w) / 4.;
    for (i, (name, ink, peaks)) in [
        ("Song", look.song.ink, [f64::from(song); 2]),
        ("Hitsounds", look.hitsounds.ink, [f64::from(hits); 2]),
        (lane, if mixer.selected_rows.is_empty() { look.active.ink } else { look.picked.ink }, [peak; 2]),
        ("Master", look.p.text, master),
    ]
    .into_iter()
    .enumerate()
    {
        let x = r.left() + tab_w + width * i as f32;
        p.vline(x, r.y_range(), Stroke::new(1., look.p.major));
        let text = Rect::from_min_size(egui::pos2(x + 4., r.top() + 4.), egui::vec2((width - 8.).max(1.), 21.));
        caption(ui, text, name, 12.5, ink);
        let meter = Rect::from_center_size(egui::pos2(x + width / 2., r.center().y + 8.), egui::vec2((width - 20.).clamp(1., 103.), 10.));
        stereo(&p, meter, peaks, true);
        let resp = ui.interact(text.union(meter), ui.scope_id().with(("mini-meter", i)), egui::Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Open mixer for {name}")));
        if resp.on_hover_text(format!("{name} · Open mixer")).clicked() {
            mixer.compact_expanded = true;
        }
    }
}

const WRITE_W: f32 = 124.;

fn header_button(ui: &egui::Ui, p: &egui::Painter, r: Rect, label: &str, on: bool) -> egui::Response {
    let resp = ui.interact(r, ui.scope_id().with(("mixer-header", label)), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, label));
    let look = Look::now();
    let (fill, stroke, ink) = if on {
        (look.lit.0, Stroke::new(1., look.lit.2), look.lit.2)
    } else if resp.hovered() {
        (look.p.hover, Stroke::new(1., look.p.major), look.p.text)
    } else {
        (look.p.control, Stroke::new(1., look.p.major), look.p.secondary)
    };
    p.rect(r, crate::theme::RADIUS_SMALL, fill, stroke, egui::StrokeKind::Inside);
    p.text(r.center(), Align2::CENTER_CENTER, label, crate::theme::semibold(11.), ink);
    resp
}

pub(super) fn header(ui: &mut egui::Ui, r: Rect, mixer: &mut Mixer, active: Option<&str>, selection: &str, shallow: bool) {
    let p = ui.painter_at(r);
    let look = Look::now();
    p.rect_filled(r, 0, look.bar);
    p.hline(r.x_range(), r.top(), Stroke::new(1., look.p.major));
    let lane = if mixer.keysounds { "Velocity" } else { "Volume" };
    for (label, selected) in [(lane, false), ("Mixer", true)] {
        let tab = if shallow {
            Rect::from_min_size(r.min + egui::vec2(4., if selected { 34. } else { 4. }), egui::vec2(84., 27.))
        } else {
            Rect::from_min_size(r.min + egui::vec2(if selected { 88. } else { 8. }, 6.), egui::vec2(if selected { 89. } else { 80. }, 27.))
        };
        let resp = ui.interact(tab, ui.scope_id().with(("mixer-tab", label)), egui::Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, label));
        if selected {
            let (fill, edge, ink) = look.lit;
            p.rect(tab, crate::theme::RADIUS_SMALL, fill, edge, egui::StrokeKind::Inside);
            for (i, y) in [5., 9., 4.].into_iter().enumerate() {
                let x = tab.left() + 11. + i as f32 * 5.;
                p.vline(x, tab.top() + 7. ..=tab.bottom() - 7., Stroke::new(1.4, ink));
                p.rect_filled(Rect::from_center_size(egui::pos2(x, tab.top() + 6. + y), egui::vec2(4., 4.)), crate::theme::RADIUS_MARK, ink);
            }
            p.text(tab.center() + egui::vec2(10., 0.), Align2::CENTER_CENTER, label, crate::theme::semibold(12.4), ink);
        } else {
            if resp.hovered() {
                p.rect_filled(tab, crate::theme::RADIUS_SMALL, look.p.hover);
            }
            caption(ui, tab, label, 12.4, look.p.secondary);
            if resp.clicked() {
                mixer.open = false;
            }
        }
    }
    if shallow {
        for (y, text, color) in [(62., active.unwrap_or(""), look.active.ink), (78., selection, look.picked.ink)] {
            if !text.is_empty() {
                let area = Rect::from_min_size(r.min + egui::vec2(4., y), egui::vec2(88., 16.));
                caption(ui, area, text, 11., color);
                ui.interact(area, ui.scope_id().with(("mix-target", y as i32)), egui::Sense::hover()).on_hover_text(text);
            }
        }
        return;
    }
    let exp = Rect::from_min_size(egui::pos2(r.right() - 34., r.top() + 5.), egui::vec2(28., 28.));
    let expanded = if mixer.compact { &mut mixer.compact_expanded } else { &mut mixer.expanded };
    let label = if *expanded { "Collapse" } else { "Expand" };
    let resp = ui.interact(exp, ui.scope_id().with("expand-mixer"), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let dy = if *expanded { 2. } else { -2. };
    let c = exp.center();
    if resp.hovered() {
        p.rect_filled(exp, crate::theme::RADIUS_SMALL, look.p.hover);
    }
    p.add(egui::Shape::line(vec![c + egui::vec2(-5., -dy), c + egui::vec2(0., dy), c + egui::vec2(5., -dy)], Stroke::new(1.6, look.p.secondary)));
    if resp.on_hover_text(format!("{label} mixer")).clicked() {
        *expanded = !*expanded;
    }
    if r.width() < 290. {
        return;
    }
    p.text(egui::pos2(r.right() - 43., r.center().y), Align2::RIGHT_CENTER, "Gain  /  dB", crate::theme::semibold(12.), look.p.secondary);
    if !mixer.keysounds && r.width() >= 370. {
        let ql = Rect::from_min_size(egui::pos2(r.right() - 174., r.top() + 7.), egui::vec2(54., 24.));
        let hint = "Q-Link (or hold Shift+Alt): move all selected lanes' faders together";
        if header_button(ui, &p, ql, "Q-Link", mixer.q_link).on_hover_text(hint).clicked() {
            mixer.q_link = !mixer.q_link;
        }
    }
    let mut room = r.width() - 310.;
    if !mixer.keysounds && r.width() >= 620. {
        room -= WRITE_W + 8.;
        let rect = Rect::from_min_size(egui::pos2(r.right() - 182. - WRITE_W, r.top() + 7.), egui::vec2(WRITE_W, 24.));
        let hint = "osu! plays your sounds without the Mixer. Make new versions with the faders and effects in them.";
        if header_button(ui, &p, rect, "Write into sounds…", false).on_hover_text(hint).clicked() {
            mixer.write_asked = true;
        }
    }
    if room < 60. {
        return;
    }
    let has_target = active.is_some_and(|t| !t.is_empty()) || !selection.is_empty();
    if has_target {
        p.vline(r.left() + 194., r.top() + 9. ..=r.top() + 30., Stroke::new(1., look.p.major));
    }
    let first = (room * 0.4).min(110.);
    for (lane, offset, width, text, color) in
        [(true, 0., first, active.unwrap_or(""), look.active.ink), (false, first, room - first, selection, look.picked.ink)]
    {
        if text.is_empty() || width < 26. {
            continue;
        }
        let c = r.min + egui::vec2(216. + offset, 20.);
        if lane {
            p.circle_stroke(c, 4.5, Stroke::new(1.3, color));
            p.circle_filled(c, 1.5, color);
        } else {
            p.add(egui::Shape::convex_polygon(
                vec![c + egui::vec2(0., -5.), c + egui::vec2(5., 0.), c + egui::vec2(0., 5.), c + egui::vec2(-5., 0.)],
                color,
                Stroke::NONE,
            ));
        }
        let area = Rect::from_min_size(c + egui::vec2(12., -12.), egui::vec2(width - 24., 24.));
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), crate::theme::semibold(12.6), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(area.width());
        let g = ui.fonts_mut(|f| f.layout_job(job));
        p.galley(area.left_center() - egui::vec2(0., g.size().y / 2.), g, color);
        ui.interact(area, ui.scope_id().with(("mix-target", lane)), egui::Sense::hover()).on_hover_text(text);
    }
}
#[expect(clippy::too_many_arguments, reason = "bus and lane strip controls share the same drawing and input")]
pub(super) fn strip(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash + Copy + std::fmt::Debug,
    size: egui::Vec2,
    name: &str,
    subtitle: Option<&str>,
    foot: (&str, &str),
    icon: StripIcon,
    colour: Option<&str>,
    (muted, solo, active, quiet, selected): (bool, bool, bool, bool, bool),
    gain: f64,
    range: (f64, f64),
    peak: f64,
    inserts: Option<&[FxSlotView]>,
    edit_sample: Option<bool>,
) -> Vec<StripAsk> {
    let mut asks = Vec::new();
    let fx = inserts.map(<[_]>::len);
    let (r, area) = ui.allocate_exact_size(size, egui::Sense::hover());
    if !ui.is_rect_visible(r) {
        return asks;
    }
    let shallow = size.y < 100.;
    let compact = size.y < 200.;
    let look = Look::now();
    let lane = matches!(icon, StripIcon::Lane(_));
    let tone = match icon {
        StripIcon::Song => look.song,
        StripIcon::Hitsounds => look.hitsounds,
        _ if active => look.active,
        _ if selected => look.picked,
        _ => look.lane,
    };
    let p = ui.painter_at(r);
    p.rect_filled(r, crate::theme::RADIUS_SMALL, tone.back);
    let stripe = if lane && !active && !selected { colour.map_or(look.p.major, |c| crate::colour::colour32(c, 255)) } else { tone.ink };
    p.rect_filled(Rect::from_min_size(r.min + egui::vec2(1., 0.), egui::vec2(size.x - 2., 2.)), crate::theme::RADIUS_MARK, stripe);

    let inset = if compact { 3. } else { 6. };
    let gap = if compact { 2. } else { 4. };
    let n = if shallow { 2. + f32::from(u8::from(fx.is_some())) + f32::from(u8::from(edit_sample.is_some())) } else { 2. };
    let w = (size.x - inset * 2. - gap * (n - 1.)) / n;
    let y = if shallow {
        r.bottom() - 24.
    } else if compact {
        r.top() + 5.
    } else {
        r.top() + 7.
    };
    let row1_h = if compact && !shallow { 18. } else { 20. };
    let cell = |i: f32| Rect::from_min_size(egui::pos2(r.left() + inset + i * (w + gap), y), egui::vec2(w, row1_h));
    for (i, label, flag, tip, ask) in [(0., "M", muted, "Mute", StripAsk::Mute), (1., "S", solo, "Solo", StripAsk::Solo)] {
        if button(ui, cell(i), ui.scope_id().with(("strip-ms", id, label)), label, &format!("{tip} {name}"), flag).clicked() {
            asks.push(ask);
        }
    }
    if shallow {
        let mut col = 2.;
        if let Some(count) = fx {
            asks.push(StripAsk::Fx(fx_button(ui, cell(col), ui.scope_id().with(("strip-fx", id)), count, name)));
            col += 1.;
        }
        if let Some(editing) = edit_sample
            && button(ui, cell(col), ui.scope_id().with(("strip-edit", id)), "e", &format!("Edit sample {name}"), editing).clicked()
        {
            asks.push(StripAsk::EditSample);
        }
    } else {
        let (row2_y, row2_h, row2_inset, row2_gap, edit_w) = if compact {
            (r.top() + 25., 17., inset, gap, if edit_sample.is_some() { 20. } else { 0. })
        } else {
            (r.top() + 31.5, 19., 6., 4., if edit_sample.is_some() { 24. } else { 0. })
        };
        if let Some(count) = fx {
            let fx_w = if edit_sample.is_some() { (size.x - row2_inset * 2. - row2_gap - edit_w).max(20.) } else { size.x - row2_inset * 2. };
            let rect = Rect::from_min_size(egui::pos2(r.left() + row2_inset, row2_y), egui::vec2(fx_w, row2_h));
            asks.push(StripAsk::Fx(fx_button(ui, rect, ui.scope_id().with(("strip-fx", id)), count, name)));
        }
        if let Some(editing) = edit_sample {
            let e_rect = Rect::from_min_size(egui::pos2(r.right() - row2_inset - edit_w, row2_y), egui::vec2(edit_w, row2_h));
            if button(ui, e_rect, ui.scope_id().with(("strip-edit", id)), "e", &format!("Edit sample {name}"), editing).clicked() {
                asks.push(StripAsk::EditSample);
            }
        }
    }

    let plate = Rect::from_min_size(egui::pos2(r.left() + 4., if shallow { r.top() + 2. } else { r.bottom() - 24. }), egui::vec2(size.x - 8., 22.));
    if !shallow {
        p.hline(plate.x_range(), plate.top(), Stroke::new(1., look.p.major));
    }
    let select_plate = plate;
    let resp = ui.interact(select_plate, ui.scope_id().with(("strip-select", id)), if lane { egui::Sense::click() } else { egui::Sense::hover() });
    if lane {
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, format!("Select lane {name}")));
        if resp.clicked() {
            asks.push(StripAsk::Select);
        }
        if resp.hovered() {
            p.rect_filled(select_plate, crate::theme::RADIUS_SMALL, Color32::from_white_alpha(14));
        }
    }
    resp.on_hover_ui(|ui| {
        ui.horizontal(|ui| {
            let (icon_r, _) = ui.allocate_exact_size(egui::vec2(14., 14.), egui::Sense::hover());
            draw_strip_icon(ui.painter(), icon_r, icon, stripe);
            ui.label(format!("{name}  {} {}", foot.0, foot.1));
        });
        if let Some(sample) = subtitle {
            ui.label(sample);
        }
        if lane {
            ui.label("Click to select lane");
        }
    });
    let set_tag = foot.0.trim_end_matches(" · skin");
    let plate_label = if lane
        && matches!(set_tag, "Normal" | "Soft" | "Drum")
        && matches!(name.split_whitespace().next(), Some("Normal" | "Whistle" | "Finish" | "Clap"))
        && !name.starts_with(set_tag)
    {
        format!("{set_tag} {name}")
    } else {
        name.to_string()
    };
    let plate_size = if compact { if plate_label.len() > 9 { 10.2 } else { 11.2 } } else { 12.8 };
    let name_ink = match quiet {
        false => tone.ink,
        true if lane && !active && !selected => look.dim_lane,
        true => look.dim,
    };
    caption(ui, select_plate, &plate_label, plate_size, name_ink);
    let level = Rect::from_center_size(egui::pos2(r.center().x, if shallow { y - 12. } else { r.bottom() - 36. }), egui::vec2(size.x - 12., 20.));
    let fader = if shallow {
        stereo(&p, Rect::from_min_size(r.min + egui::vec2(6., 23.), egui::vec2(size.x - 12., 9.)), [peak; 2], true);
        Rect::from_min_max(egui::pos2(r.left() + 6., r.top() + 33.), egui::pos2(r.right() - 6., level.top()))
    } else {
        let top = r.top() + if compact { 45. } else { 55. };
        let slot_id = ui.scope_id().with(("strip-insert", id));
        let room = Rect::from_min_max(egui::pos2(r.left() + inset, top), egui::pos2(r.right() - inset, level.top() - 2.));
        let top = top + insert_buttons(ui, room, slot_id, name, inserts.unwrap_or_default(), &mut asks);
        if fx.is_some() {
            asks.extend(dropped_insert(ui, &area, slot_id));
        }
        Rect::from_min_max(egui::pos2(r.center().x - 31., top), egui::pos2(r.center().x + 23., level.top() - 2.))
    };
    let (next, commit) = fader_in_rect(ui, fader, (id, name), gain, range, [peak; 2], active);
    let typed = volume::readout(ui, level, ui.scope_id().with(("strip-db", id)), name, gain, range, if compact { 11. } else { 12.5 });
    if let Some(g) = typed.or(next) {
        asks.push(StripAsk::Gain(g));
    }
    if commit || typed.is_some() {
        asks.push(StripAsk::CommitGain);
    }
    asks
}
pub(super) fn master(ui: &mut egui::Ui, r: Rect, app: &mut Application, mixer: &mut Mixer, peaks: [f64; 2], peak: f64, phase: Option<f64>) {
    let drop_id = ui.scope_id().with("master-drop");
    let drop_area = ui.interact(r, drop_id, egui::Sense::hover());
    let p = ui.painter_at(r);
    let look = Look::now();
    p.rect_filled(r, 0, look.bar);
    p.vline(r.left(), r.y_range(), Stroke::new(1., look.p.major));
    let wide = r.width() > 150. && r.height() >= 235.;
    let shallow = r.height() < 110.;
    let area = |x, y, w, h| Rect::from_min_size(r.min + egui::vec2(x, y), egui::vec2(w, h));
    let label = |ui: &mut egui::Ui, rect: Rect, text: &str, accessible: &str, size: f32| {
        let resp = ui.interact(rect, ui.scope_id().with(("master-label", accessible)), egui::Sense::hover());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, accessible));
        p.text(rect.left_center(), Align2::LEFT_CENTER, text, crate::theme::semibold(size), if size >= 12. { look.p.text } else { look.p.secondary });
    };
    let gain = f64::from(app.preferences().master_gain);
    let h = r.height();
    let w = r.width();
    let (fader, level) = if wide {
        label(ui, area(14., 6., 145., 23.), "Master", "Master output", 14.);
        ui.interact(area(14., 6., 145., 23.), ui.scope_id().with("master-mon-tip"), egui::Sense::hover())
            .on_hover_text("Monitoring only — never baked into saved/exported maps");
        let device = app.device_name();
        let dev = area(14., 29., w - 26., 20.);
        let mut job = egui::text::LayoutJob::simple_singleline(device.to_string(), FontId::proportional(12.), look.p.secondary);
        job.wrap = egui::text::TextWrapping::truncate_at_width(dev.width());
        let g = ui.fonts_mut(|f| f.layout_job(job));
        p.galley(dev.left_center() - egui::vec2(0., g.size().y / 2.), g, look.p.secondary);
        ui.interact(dev, ui.scope_id().with("master-device"), egui::Sense::hover()).on_hover_text(device);
        label(ui, area(95., 61., 76., 20.), "Level", "Level", 11.);
        label(ui, area(95., 111., 76., 20.), "Peak", "Peak", 11.);
        p.text(r.min + egui::vec2(95., 145.), Align2::LEFT_CENTER, format!("{} dB", peak_text(peak)), FontId::monospace(12.), look.p.secondary);
        (area(15., 59., 63., h - 108.), area(89., 83., 82., 22.))
    } else if shallow {
        label(ui, area(6., 2., 56., 21.), "Master", "Master output", 12.4);
        ui.interact(area(6., 2., 56., 21.), ui.scope_id().with("master-mon-tip-s"), egui::Sense::hover())
            .on_hover_text("Monitoring only — never baked into saved/exported maps");
        label(ui, area(w - 55., 2., 54., 21.), &peak_text(peak), "Peak", 10.);
        label(ui, area(6., h - 46., 30., 20.), "Level", "Level", 10.);
        stereo(&p, area(6., 23., w - 12., 9.), peaks, true);
        (area(6., 33., w - 12., h - 80.), area(38., h - 46., w - 44., 20.))
    } else {
        label(ui, area(12., 3., w - 18., 21.), "Master", "Master output", 14.);
        ui.interact(area(12., 3., w - 18., 21.), ui.scope_id().with("master-mon-tip-c"), egui::Sense::hover())
            .on_hover_text("Monitoring only — never baked into saved/exported maps");
        label(ui, area(5., h - 50., 31., 20.), "Level", "Level", 10.);
        label(ui, area(w - 46., 3., 46., 21.), &peak_text(peak), "Peak", 10.);
        (area(15., 26., 63., h - 79.), area(36., h - 50., w - 40., 20.))
    };
    let (next, commit) = fader_in_rect(ui, fader, ("master", "Master"), gain, (0.2, 1.), peaks, false);
    let typed = volume::readout(ui, level, ui.scope_id().with("master-db"), "Master", gain, (0.2, 1.), if wide { 12. } else { 10. });
    if let Some(g) = typed.or(next) {
        app.update_preferences(|prefs| prefs.master_gain = g.clamp(0.2, 1.) as f32);
        app.gains_changed();
    }
    if commit || typed.is_some() {
        app.save_preferences();
    }
    let bar = if wide { area(94., h - 69., 72., 4.) } else { area(6., h - 27., w - 12., 2.) };
    if wide {
        stereo(&p, area(94., h - 86., 72., 10.), peaks, true);
    }
    p.rect_filled(bar, crate::theme::RADIUS_MARK, look.well);
    p.vline(bar.center().x, bar.y_range(), Stroke::new(1., look.p.secondary));
    if let Some(value) = phase {
        let x = bar.center().x + value.clamp(-1., 1.) as f32 * (bar.width() / 2. - 2.);
        p.rect_filled(
            Rect::from_center_size(egui::pos2(x, bar.center().y), egui::vec2(4., 4.)),
            crate::theme::RADIUS_MARK,
            if value < 0. { METER_CLIP } else { METER_GREEN },
        );
    }
    let (x, y, fx_w, bh) = if wide { (12., h - 43., 44., 27.) } else { (4., h - 23., 30., 20.) };
    let count = mixer.fx.as_ref().and_then(|f| f.strips.get("master")).map_or(0, Vec::len);
    let fx = fx_button(ui, area(x, y, fx_w, bh), ui.scope_id().with("master-fx"), count, "Master");
    fx_menu::show(&fx, app, mixer, "master", "Master");
    if let Some(ask) = dropped_insert(ui, &drop_area, drop_id) {
        fx_menu::insert_ask(app, mixer, "master", ask);
    }
    let sx = x + fx_w + if wide { 6. } else { 3. };
    if button(ui, area(sx, y, w - sx - x, bh), ui.scope_id().with("master-spectrum"), "Spectrum", "The master output's spectrum and pitch", mixer.spectrum.open)
        .clicked()
    {
        mixer.spectrum.toggle(app);
    }
}
