//! One sound bank for every section of the song. Return only explicit audition requests.
mod palette;
use super::*;
use egui::{Align, Layout, Slider, Stroke};

const OUTLINE_SECONDS: f64 = 0.15;

pub(super) fn active(request: Option<(f64, u64)>, now: f64, frame: u64) -> bool {
    request.is_some_and(|(start, last)| frame <= last + 1 && (0.0..OUTLINE_SECONDS).contains(&(now - start)))
}

fn audition_mark(ui: &Ui, center: egui::Pos2, ink: egui::Color32, muted: bool, button: &egui::Response) {
    let now = ui.input(|i| i.time);
    let frame = ui.ctx().cumulative_frame_nr();
    let request = if button.clicked() { Some((now, frame)) } else { ui.data(|d| d.get_temp::<(f64, u64)>(button.id)) };
    let p = ui.painter();
    if muted {
        hit_diamond(p, center, 8., CARD, Stroke::new(1.5, DIM));
        p.line_segment([center + vec2(-7., 7.), center + vec2(7., -7.)], (1.7, DIM));
    } else {
        hit_diamond(p, center, 8., ink, Stroke::NONE);
    }
    if let Some((start, _)) = request.filter(|_| active(request, now, frame)) {
        ui.data_mut(|d| d.insert_temp(button.id, (start, frame)));
        hit_diamond(p, center, 11., egui::Color32::TRANSPARENT, Stroke::new(1.5, if muted { DIM } else { INK }));
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(OUTLINE_SECONDS - (now - start)));
    }
}

pub(super) fn show(ui: &mut Ui, setup: &mut ClickSetup) -> Option<u8> {
    let preset = setup.preset_kit();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Sound set").font(semibold(16.)));
        ui.colored_label(CYAN, RichText::new(preset.map_or("Custom", ClickKit::name)).font(semibold(16.)));
        ui.separator();
        let hint = if preset.is_some() {
            "Choose a set for all four voices, or mix sounds below."
        } else {
            "Diamonds match the voices below. Choosing a set resets all four sounds, pitches and volumes."
        };
        ui.colored_label(DIM, hint);
    });
    let width = (ui.available_width() - 4. * ui.spacing().item_spacing.x) / 5.;
    let voices = setup.slots;
    for row in ClickKit::ALL.chunks(5) {
        ui.horizontal(|ui| {
            for &kit in row {
                let button = palette::preset(ui, kit, preset == Some(kit), width);
                if preset.is_none() {
                    // Fixed columns read Strong to Soft, in the same order as the rows.
                    for (i, slot) in voices.iter().enumerate().filter(|(_, slot)| slot.kit == kit) {
                        let at = button.rect.right_center() - vec2(11. + i as f32 * 10., 0.);
                        let ink = accent_color(i as u8 + 1);
                        if slot.volume == 0 {
                            hit_diamond(ui.painter(), at, 4., egui::Color32::TRANSPARENT, Stroke::new(1.2, ink));
                        } else {
                            hit_diamond(ui.painter(), at, 4., ink, Stroke::NONE);
                        }
                    }
                }
                if button.clicked() {
                    *setup = ClickSetup::preset(kit);
                }
            }
        });
    }
    ui.separator();
    let mut audition = None;
    for (level, name) in [(4u8, "Strong"), (3, "Accent"), (2, "Normal"), (1, "Soft")] {
        let slot = &mut setup.slots[usize::from(level - 1)];
        let ink = accent_color(level);
        ui.push_id(level, |ui| {
            egui::Frame::new().fill(CARD).corner_radius(RADIUS_SMALL).inner_margin(7).show(ui, |ui| {
                ui.set_width(850.);
                ui.spacing_mut().item_spacing.x = 6.;
                ui.horizontal(|ui| {
                    let (mark, _) = ui.allocate_exact_size(vec2(20., 28.), egui::Sense::hover());
                    ui.allocate_ui_with_layout(vec2(95., 34.), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(95.);
                        ui.spacing_mut().item_spacing.y = 0.;
                        ui.label(RichText::new(name).color(ink).font(semibold(14.)));
                        ui.add(egui::Label::new(RichText::new(slot.kit.voice_name(level)).color(DIM).size(12.)).truncate());
                    });
                    let label = format!("Audition {name}");
                    let muted = slot.volume == 0;
                    let tip = if muted { format!("{name} is muted at 0% volume.") } else { format!("Play one {name} click") };
                    let button = icon_button(ui, Symbol::Play, &label, &tip, true, false, false, 32., 30.);
                    audition_mark(ui, mark.center(), ink, muted, &button);
                    if button.clicked() {
                        audition = Some(level);
                    }

                    let family = ui.add_sized([125., 26.], Button::new(slot.kit.name())).accessible_name(format!("{name} family"));
                    let center = family.rect.right_center() - vec2(12., 0.);
                    ui.painter().add(egui::Shape::convex_polygon(
                        vec![center + vec2(-4., -2.), center + vec2(4., -2.), center + vec2(0., 3.)],
                        INK,
                        Stroke::NONE,
                    ));
                    let mut popup = egui::Popup::menu(&family);
                    if level <= 2 {
                        popup = popup.align(egui::emath::RectAlign::TOP_START);
                    }
                    popup.show(|ui| {
                        for row in ClickKit::ALL.chunks(3) {
                            ui.horizontal(|ui| {
                                for &kit in row {
                                    if ui
                                        .add_sized([112., 25.], toggle(kit.name(), slot.kit == kit))
                                        .accessible_name(format!("{name} {}", kit.name()))
                                        .clicked()
                                    {
                                        slot.kit = kit;
                                        ui.close();
                                    }
                                }
                            });
                        }
                    });
                    ui.separator();
                    ui.spacing_mut().slider_width = 142.;
                    ui.visuals_mut().selection.bg_fill = ink;
                    let pitch_tip = "Pitch in semitones (st). 12 semitones make one octave.";
                    ui.label("Pitch").on_hover_text(pitch_tip);
                    ui.allocate_ui_with_layout(vec2(210., 30.), Layout::left_to_right(Align::Center), |ui| {
                        ui.set_width(210.);
                        ui.add(Slider::new(&mut slot.pitch, -12..=12).trailing_fill(true).suffix(" st"))
                            .accessible_name(format!("{name} pitch"))
                            .on_hover_text(pitch_tip);
                    });
                    ui.label("Volume");
                    ui.add(Slider::new(&mut slot.volume, 0..=100).trailing_fill(true).suffix("%")).accessible_name(format!("{name} volume"));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(
                            ui,
                            Symbol::Undo,
                            &format!("Reset {name}"),
                            &format!("Reset {name} to 0 st and 100% volume. Keep the chosen sound."),
                            true,
                            false,
                            false,
                            32.,
                            30.,
                        )
                        .clicked()
                        {
                            slot.pitch = 0;
                            slot.volume = 100;
                        }
                    });
                });
            });
        });
    }
    audition
}
