use super::*;
use dawsu_timing_session::SNAP_DIVISORS;
use egui::{Align2, FontId, Modifiers, Stroke};

impl TimingApp {
    pub(super) fn snap_controls(&mut self, ui: &mut Ui) {
        let grid = &mut self.timeline;
        if icon_button(
            ui,
            Symbol::Magnet,
            "Grid snap",
            "Snap timeline edits and seeks   G\nHold Alt to bypass. Beat detail stays precise.",
            true,
            grid.snap_enabled,
            true,
            89.,
            26.,
        )
        .clicked()
        {
            grid.snap_enabled = !grid.snap_enabled;
        }
        let button =
            ui.add(Button::new("").fill(CARD).min_size(vec2(57., 26.))).accessible_name("Beat snap divisor").on_hover_text("Beat snap divisor   [ / ]");
        let center = button.rect.center();
        let ink = if grid.snap_enabled { CYAN } else { INK };
        ui.painter().text(center - vec2(6., 0.), Align2::CENTER_CENTER, format!("1/{}", grid.divisor()), FontId::monospace(13.), ink);
        ui.painter().add(egui::Shape::convex_polygon(vec![center + vec2(13., -2.), center + vec2(21., -2.), center + vec2(17., 2.)], ink, Stroke::NONE));
        egui::Popup::menu(&button).width(240.).show(|ui| {
            ui.set_width(240.);
            ui.spacing_mut().item_spacing.y = 2.;
            ui.spacing_mut().interact_size.y = 25.;
            ui.label(RichText::new("Divide each beat").font(semibold(14.)));
            for d in SNAP_DIVISORS {
                let selected = grid.divisor() == d;
                let label = format!("1/{d}");
                let row = ui.add(Button::new("").selected(selected).min_size(vec2(240., 25.))).accessible_name(&label);
                let p = ui.painter();
                let start = row.rect.left_center() + vec2(8., 0.);
                p.text(start, Align2::LEFT_CENTER, label, FontId::monospace(13.), if selected { CYAN } else { INK });
                if matches!(d, 3 | 6) {
                    p.text(start + vec2(42., 0.), Align2::LEFT_CENTER, "Triplets", semibold(12.), tick_color(d));
                }
                let base = start + vec2(108., 7.);
                p.line_segment([base, base + vec2(112., 0.)], (1., MAJOR));
                for i in 0..=d {
                    // The smallest n for which n * i/d is an integer is the reduced denominator.
                    let denominator = (1..=d).find(|&n| (i * n).is_multiple_of(d)).unwrap_or(d);
                    let height = match denominator {
                        1 => 15.,
                        2 => 11.,
                        3 | 4 => 9.,
                        _ => 6.,
                    };
                    let x = base.x + 112. * f32::from(i) / f32::from(d);
                    p.vline(x, base.y - height..=base.y, (1.5, tick_color(denominator)));
                }
                if row.clicked() {
                    grid.set_divisor(d);
                    ui.close();
                }
            }
            ui.separator();
            ui.label("Choose a division to snap the timeline.");
            ui.colored_label(DIM, "Beat detail still aligns to the mix.");
        });
    }

    pub(super) fn grid_shortcut(&mut self, ctx: &egui::Context) -> bool {
        // Shift turns the number row into punctuation on many keyboard layouts.
        let digits = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
        let shortcut = ctx.input(|i| {
            i.events.iter().find_map(|e| {
                let egui::Event::Key { key, physical_key, pressed: true, modifiers, .. } = e else { return None };
                if *modifiers == Modifiers::SHIFT {
                    let index = digits.iter().position(|k| k == key || Some(*k) == *physical_key)?;
                    Some((*key, *modifiers, Some(SNAP_DIVISORS[index])))
                } else if modifiers.is_none() && matches!(key, Key::G | Key::OpenBracket | Key::CloseBracket) {
                    Some((*key, *modifiers, None))
                } else {
                    None
                }
            })
        });
        let Some((key, modifiers, divisor)) = shortcut else { return false };
        ctx.input_mut(|i| i.consume_key(modifiers, key));
        if let Some(d) = divisor {
            self.timeline.set_divisor(d);
        } else if key == Key::G {
            self.timeline.snap_enabled = !self.timeline.snap_enabled;
        } else {
            let index = SNAP_DIVISORS.partition_point(|&d| d < self.timeline.divisor());
            let next = if key == Key::OpenBracket { index.saturating_sub(1) } else { (index + 1).min(SNAP_DIVISORS.len() - 1) };
            self.timeline.set_divisor(SNAP_DIVISORS[next]);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};

    fn demo() -> TimingApp {
        let mut session = dawsu_timing_session::Session::silent(std::env::temp_dir().join(format!("timing-snap-{}", std::process::id())));
        session.demo();
        TimingApp::new(session)
    }

    #[test]
    fn minimum_toolbar_and_all_divisors_fit_and_menu_blocks_shortcuts() {
        let mut h =
            Harness::builder().with_size([1000., 600.]).with_context_setup(crate::theme::apply).build_ui_state(|ui, app: &mut TimingApp| app.draw(ui), demo());
        h.run();
        let row = ["Song volume", "Click", "Tap  T", "Beat 1 is here", "Grid snap", "Beat snap divisor", "Follow"].map(|s| h.get_by_label(s).rect());
        for pair in row.windows(2) {
            assert!(pair[0].right() <= pair[1].left() && pair[1].right() <= 1000. && (pair[0].center().y - pair[1].center().y).abs() < 2., "{row:?}");
        }
        h.get_by_label("Beat snap divisor").click();
        h.run();
        h.key_press(Key::G);
        h.run();
        assert!(!h.state().timeline.snap_enabled);
        for d in SNAP_DIVISORS {
            let rect = h.get_by_label(&format!("1/{d}")).rect();
            assert!(rect.right() <= 1000. && rect.bottom() <= 600.);
        }
        h.get_by_label("1/6").click();
        h.run();
        assert!(h.state().timeline.snap_enabled);
        assert_eq!(h.state().timeline.divisor(), 6);
        h.get_by_label("Grid snap").click();
        h.run();
        assert!(!h.state().timeline.snap_enabled);
    }

    #[test]
    fn shortcuts_step_and_set_a_triplet_downbeat() {
        let mut h =
            Harness::builder().with_context_setup(crate::theme::apply).with_size([1280., 720.]).build_ui_state(|ui, app: &mut TimingApp| app.draw(ui), demo());
        h.run();
        h.key_press_modifiers(egui::Modifiers::ALT, Key::G);
        h.run();
        assert!(!h.state().timeline.snap_enabled);
        h.key_press_modifiers(egui::Modifiers::SHIFT, Key::Num9);
        h.run();
        for (key, divisor) in [(Key::CloseBracket, 12), (Key::CloseBracket, 16), (Key::OpenBracket, 12)] {
            h.key_press(key);
            h.run();
            assert_eq!(h.state().timeline.divisor(), divisor);
        }
        h.key_press_modifiers(egui::Modifiers::SHIFT, Key::Num3);
        h.run();
        h.state_mut().session.seek(500.);
        h.key_press(Key::ArrowRight);
        h.run();
        let tick = 500. + 500. / 3.;
        assert!((h.state().session.player.position_ms() - tick).abs() < 0.02);
        h.key_press(Key::Num1);
        h.run();
        assert!(h.state().session.song.as_ref().unwrap().sheet.lines.iter().any(|line| (line.time_ms - tick).abs() < 1e-6));
    }

    #[test]
    fn focused_input_keeps_grid_keys() {
        let mut h = Harness::builder().with_context_setup(crate::theme::apply).with_size([1280., 720.]).build_ui_state(
            |ui, (app, text): &mut (TimingApp, String)| {
                egui::Panel::top("input").show(ui, |ui| {
                    let field = ui.text_edit_singleline(text).accessible_name("Song name");
                    if !field.has_focus() {
                        field.request_focus();
                    }
                });
                app.draw(ui);
            },
            (demo(), String::new()),
        );
        h.run();
        h.key_press(Key::G);
        h.run();
        assert!(!h.state().0.timeline.snap_enabled);
    }
}
