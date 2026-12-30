use crate::theme::*;
use dawsu_timing_session::{Document, Line};
use eframe::egui::{self, RichText, Ui, vec2};

pub(crate) struct Conflict {
    filename: String,
    draft: String,
    map: String,
    custom: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Choice {
    Keep,
    Map,
}

fn summary(lines: &[Line]) -> String {
    let Some(first) = lines.first() else { return "No red lines".into() };
    let (low, high) = lines.iter().map(Line::bpm).fold((first.bpm(), first.bpm()), |(lo, hi), bpm| (lo.min(bpm), hi.max(bpm)));
    let tempo = |bpm: f64| format!("{bpm:.3}").trim_end_matches('0').trim_end_matches('.').to_owned();
    let (low, high) = (tempo(low), tempo(high));
    let range = if low == high { low } else { format!("{low}–{high}") };
    let noun = if lines.len() == 1 { "red line" } else { "red lines" };
    format!("{} {noun} · {range} BPM", lines.len())
}

impl Conflict {
    pub(super) fn new(doc: &Document) -> Self {
        let mut draft = "Draft  ".to_owned();
        let mut map = "Map   ".to_owned();
        let custom = !doc.track.is_empty();
        if custom {
            if let Some(sig) = doc.track.whole.as_ref().or_else(|| doc.track.changes.first().map(|change| &change.signature)) {
                let more = if doc.track.changes.is_empty() { "" } else { " …" };
                draft = format!("Local {}/{}{more} ·", sig.numerator, sig.denominator);
            }
            if let Some(first) = doc.source.map_lines.first() {
                let more = if doc.source.map_lines.iter().any(|line| line.meter != first.meter) { " …" } else { "" };
                map = format!("Map {}/4{more} ·", first.meter);
            }
        }
        Self {
            filename: doc
                .source
                .map_path
                .as_deref()
                .and_then(|path| path.file_name())
                .map_or_else(|| "Opened difficulty".into(), |name| name.to_string_lossy().into_owned()),
            draft: format!("{draft} {}", summary(&doc.sheet.lines)),
            map: format!("{map} {}", summary(&doc.source.map_lines)),
            custom,
        }
    }

    pub(super) fn show(&self, ui: &mut Ui) -> Option<Choice> {
        let mut choice = None;
        egui::Panel::top("draft comparison")
            .frame(egui::Frame::NONE.fill(egui::Color32::from_rgb(39, 34, 30)).inner_margin(egui::Margin::symmetric(12, 6)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.;
                    let width = (ui.available_width() - 650.).max(200.);
                    let column = egui::Layout::top_down(egui::Align::Min);
                    ui.allocate_ui_with_layout(vec2(width, 42.), column, |ui| {
                        ui.set_width(width);
                        ui.label(RichText::new("Your draft differs from this map").font(semibold(14.)).color(BRIGHT));
                        ui.add(egui::Label::new(&self.filename).truncate()).on_hover_text(&self.filename);
                    });
                    ui.allocate_ui_with_layout(vec2(320., 42.), column, |ui| {
                        ui.set_width(320.);
                        for (text, color) in [(&self.draft, TEAL), (&self.map, INK)] {
                            ui.add(egui::Label::new(RichText::new(text).color(color)).truncate()).on_hover_text(text);
                        }
                    });
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .add_sized([108., 26.], egui::Button::new("Keep draft"))
                                .on_hover_text("Keep all draft timing, locks and click patterns.")
                                .clicked()
                            {
                                choice = Some(Choice::Keep);
                            }
                            let label = if self.custom { "Use map + meter" } else { "Use timing from map" };
                            let button = ui.add_sized([164., 26.], egui::Button::new(RichText::new(label).color(CYAN)));
                            let button = if self.custom { button.on_hover_text(crate::controls::MAP_METER_TIP) } else { button };
                            if button.clicked() {
                                choice = Some(Choice::Map);
                            }
                        });
                        let hint = if self.custom { "Clears local clicks. Undo restores them." } else { "Locked beats stay in place and may add red lines." };
                        ui.label(RichText::new(hint).size(12.));
                    });
                });
            });
        choice
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};

    #[test]
    fn converted_map_names_both_meters_and_warns_before_replacing_the_pattern() {
        use dawsu_timing_session::{MeterTrack, Session, Signature};
        let mut session = Session::silent(std::env::temp_dir().join(format!("timing-pattern-{}", std::process::id())));
        session.demo();
        session.set_meter_track(MeterTrack { whole: Some(Signature::plain(7, 8)), changes: vec![] }).unwrap();
        session.seek(500.);
        let doc = session.song.as_mut().unwrap();
        let source = std::sync::Arc::make_mut(&mut doc.source);
        source.map_path = Some("Double Steps.osu".into());
        source.map_lines = vec![Line::new(500., 250., 7)];
        let prompt = Conflict::new(doc);
        assert!(prompt.draft.contains("Local 7/8"));
        assert!(prompt.map.contains("7/4"));
        let mut h = Harness::builder().with_size([1000., 600.]).with_pixels_per_point(1.25).with_context_setup(crate::theme::apply).build_ui_state(
            move |ui, app: &mut crate::TimingApp| {
                let _ = prompt.show(ui);
                app.header(ui);
                ui.set_width(280.);
                app.inspector(ui);
            },
            crate::TimingApp::new(session),
        );
        h.run();
        let map = h.get_by_label("Use map + meter").rect();
        assert!(map.left() >= h.get_by_label("Keep draft").rect().right() && map.right() <= 1000.);
        assert!(h.get_by_label("Clears local clicks. Undo restores them.").rect().right() <= 1000.);
        assert!(h.get_by_label("Map + meter").rect().right() <= h.get_by_label("Use detected").rect().left());
        assert!(h.get_by_label("Local").rect().right() <= h.get_by_label("7/8  1.1").rect().left());
        let _ = h.get_by_label("Map beat");
    }

    #[test]
    fn compares_counts_and_tempo_ranges() {
        let a = Line::new(500., 500., 4);
        let b = Line::new(4500., 400., 4);
        let c = Line::new(20500., 500., 4);
        assert_eq!(summary(&[a]), "1 red line · 120 BPM");
        assert_eq!(summary(&[a, b, c]), "3 red lines · 120–150 BPM");
        assert_eq!(summary(&[]), "No red lines");
    }

    #[test]
    fn long_filename_leaves_both_choices_visible_at_minimum_width() {
        let prompt = Conflict {
            filename: format!("{} [Expert].osu", "長い曲名".repeat(60)),
            draft: "Draft   1 red line · 120 BPM".into(),
            map: "Map   3 red lines · 120–150 BPM".into(),
            custom: false,
        };
        let mut h = Harness::builder().with_size([1000., 600.]).with_context_setup(crate::theme::apply).build_ui_state(
            move |ui, choice: &mut Option<Choice>| {
                if let Some(action) = prompt.show(ui) {
                    *choice = Some(action);
                }
                let _ = ui.button("Use map timing");
            },
            None,
        );
        h.run();
        let keep = h.get_by_label("Keep draft");
        let map = h.get_by_label("Use timing from map");
        assert!(keep.rect().right() <= map.rect().left() && map.rect().right() <= 1000.);
        assert!(h.get_by_label("Use map timing").rect().top() < 90.);
        keep.click();
        h.run();
        assert_eq!(*h.state(), Some(Choice::Keep));
        h.get_by_label("Use timing from map").click();
        h.run();
        assert_eq!(*h.state(), Some(Choice::Map));
    }
}
