use super::*;
use crate::timeline::View;

impl TimingApp {
    pub(super) fn zoom_controls(&mut self, ui: &mut Ui) {
        let button = icon_button(ui, Symbol::WaveZoom, "Waveform zoom", "Waveform zoom · Adjust time, amplitude and row height", true, false, false, 28., 26.);
        egui::Popup::from_toggle_button_response(&button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .layout(egui::Layout::top_down(egui::Align::Min))
            .width(410.)
            .show(|ui| {
                ui.set_width(410.);
                ui.spacing_mut().item_spacing = vec2(6., 6.);
                ui.spacing_mut().button_padding.x = 5.;
                ui.label(RichText::new("Zoom by view").font(semibold(16.)));
                ui.colored_label(DIM, "Display only • Playback volume stays the same.");
                ui.separator();
                let timeline = &mut self.timeline;
                egui::Grid::new("waveform_axes").spacing([10., 5.]).show(ui, |ui| {
                    ui.label("");
                    ui.colored_label(CYAN, "Time");
                    ui.colored_label(TEAL, "Amplitude");
                    ui.end_row();
                    for (view, name) in [(View::Overview, "Song overview"), (View::Rows, "Stacked bars"), (View::Detail, "Beat detail")] {
                        ui.label(name);
                        let time = timeline.time_zoom(view);
                        let gain = timeline.wave_gain(view);
                        let x = stepper(ui, name, false, time as f32);
                        let y = stepper(ui, name, true, gain);
                        if x != 0 {
                            timeline.zoom_time(view, x);
                        }
                        if y != 0 {
                            timeline.zoom_gain(view, y);
                        }
                        let reset = format!("Reset {name}");
                        if icon_button(ui, Symbol::Fit, &reset, &reset, true, false, false, 26., 26.).clicked() {
                            timeline.reset_view(view);
                        }
                        ui.end_row();
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("Bar height");
                    for height in [28, 42, 56, 84] {
                        if ui.add(Button::new(format!("{height} px")).min_size(vec2(57., 26.)).selected(timeline.row_height() == height)).clicked() {
                            timeline.set_row_height(height);
                        }
                    }
                });
                ui.separator();
                ui.colored_label(DIM, "Alt or Ctrl + wheel changes time • Shift + wheel changes level");
                ui.colored_label(DIM, "Wheel over a zoomed song overview to pan.");
            });
    }
}

fn stepper(ui: &mut Ui, name: &str, vertical: bool, value: f32) -> i32 {
    let (axis, less, more) = if vertical { ("amplitude", Symbol::Lower, Symbol::Raise) } else { ("time zoom", Symbol::Left, Symbol::Right) };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.;
        let arrow = |ui: &mut Ui, glyph, action| {
            let label = format!("{name}: {action} {axis}");
            icon_button(ui, glyph, &label, &label, true, false, false, 26., 26.).clicked()
        };
        let down = arrow(ui, less, "decrease");
        ui.add_sized([48., 26.], egui::Label::new(RichText::new(format!("{value}×")).monospace().color(if vertical { TEAL } else { CYAN })));
        let up = arrow(ui, more, "increase");
        i32::from(up) - i32::from(down)
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};

    #[test]
    fn zoom_toolbar_fits_at_fractional_scale_and_popup_edits_views_independently() {
        for (width, scale) in [(1000., 1.), (1000., 1.25), (1224., 1.5), (1400., 1.25)] {
            let mut session = dawsu_timing_session::Session::silent(std::env::temp_dir().join(format!("timing-zoom-{}", std::process::id())));
            session.demo();
            let mut h = Harness::builder()
                .with_size([width, 600.])
                .with_pixels_per_point(scale)
                .with_context_setup(crate::theme::apply)
                .build_ui_state(|ui, app: &mut TimingApp| app.draw(ui), TimingApp::new(session));
            h.run();
            let zoom = h.get_by_label("Waveform zoom").rect();
            assert!((zoom.center().y - h.get_by_label("Song volume").rect().center().y).abs() < 2. && zoom.right() <= width - 28., "{width} {scale} {zoom:?}");
            if width != 1000. || scale != 1. {
                continue;
            }
            h.get_by_label("Waveform zoom").click();
            h.run();
            for label in ["Song overview: increase time zoom", "Beat detail: increase amplitude", "84 px"] {
                let button = h.get_by_label(label);
                assert!(button.rect().right() <= width && button.rect().bottom() <= 600.);
                button.click();
                h.run();
            }
            assert_eq!(h.state().timeline.time_zoom(View::Overview), 2);
            assert_eq!(h.state().timeline.wave_gain(View::Detail), 2.);
            assert_eq!(h.state().timeline.row_height(), 84);
            h.get_by_label("Reset Song overview").click();
            h.run();
            assert_eq!(h.state().timeline.time_zoom(View::Overview), 1);
            assert_eq!(h.state().timeline.wave_gain(View::Detail), 2.);
            assert_eq!(h.state().timeline.row_height(), 84);
            h.key_press(Key::Escape);
            h.run();
            h.state_mut().help = true;
            h.run();
            assert!(h.get_by_label("Timing shortcuts").rect().top() >= 0.);
            assert!(h.get_by_label("Close").rect().bottom() <= 600.);
        }
    }
}
