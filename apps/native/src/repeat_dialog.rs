//! The part of the Repeat… dialog that shows where the copies go before Repeat adds them.

use dawsu_application::{Application, MAX_REPEAT_GAP, RepeatSuggestion, RepeatView, ViewStateToken};
use eframe::egui::{self, RichText};

/// One row of the dialog: a label, and the control it names.
pub type Row<'a> = &'a dyn Fn(&mut egui::Ui, &str, &mut dyn FnMut(&mut egui::Ui, egui::Id));

/// The map and selection a preview was made for, and the two fields.
type PreviewOf = ((ViewStateToken, u64), u32, u32);

#[derive(Default)]
pub struct RepeatPart {
    suggestion: Option<RepeatSuggestion>,
    /// The mapper chose the gap, so a new selection does not replace it.
    gap_chosen: bool,
    preview: Option<(PreviewOf, Option<RepeatView>)>,
}

/// What the hits, the selection, the snap and the tempo hang on. Cheap enough for each frame.
fn state_of(app: &Application) -> (ViewStateToken, u64) {
    (app.view_state_token().without_transport(), app.document().map_or(0, |d| d.composer.selected.version()))
}

impl RepeatPart {
    /// The dialog as it opens, and the gap it opens with.
    pub fn start(app: &Application) -> (Self, u32) {
        let suggestion = app.repeat_suggestion();
        (Self { suggestion, ..Self::default() }, suggestion.map_or(1, |s| s.gap_steps))
    }

    /// Counts again only when the map, the selection or a field changed.
    fn refresh(&mut self, app: &Application, copies: u32, gap: &mut u32) {
        let state = state_of(app);
        if self.preview.as_ref().is_some_and(|((before, ..), _)| *before != state) {
            self.suggestion = app.repeat_suggestion();
            if let Some(suggestion) = self.suggestion.filter(|_| !self.gap_chosen) {
                *gap = suggestion.gap_steps;
            }
        }
        let of = (state, copies, *gap);
        if self.preview.as_ref().is_none_or(|(before, _)| *before != of) {
            self.preview = Some((of, app.repeat_preview(copies, *gap)));
        }
    }

    /// False when Repeat would add nothing.
    pub fn adds_hits(&self) -> bool {
        self.preview.as_ref().and_then(|(_, view)| view.as_ref()).is_some_and(|view| view.preview.counts.is_none_or(|counts| counts.added > 0))
    }

    pub fn show(&mut self, ui: &mut egui::Ui, app: &Application, row: Row<'_>, copies: &mut u32, gap: &mut u32) {
        self.refresh(app, *copies, gap);
        row(ui, "Copies", &mut |ui, label_id| {
            ui.add(egui::DragValue::new(copies).range(1..=64)).labelled_by(label_id);
        });
        row(ui, "Gap in snap steps", &mut |ui, label_id| {
            self.gap_chosen |= ui.add(egui::DragValue::new(gap).range(1..=MAX_REPEAT_GAP)).labelled_by(label_id).changed();
        });
        if let Some(RepeatSuggestion { gap_steps, bars: Some(bars) }) = self.suggestion {
            let label = if bars == 1 { "Repeat every bar".to_owned() } else { format!("Repeat every {bars} bars") };
            row(ui, "", &mut |ui, _| {
                if ui.selectable_label(*gap == gap_steps, &label).clicked() {
                    *gap = gap_steps;
                    self.gap_chosen = false;
                }
            });
        } else if self.suggestion.is_some_and(|s| s.gap_steps == MAX_REPEAT_GAP) {
            ui.label(format!("The maximum gap is {MAX_REPEAT_GAP} steps."));
        }
        self.refresh(app, *copies, gap);
        let p = crate::theme::palette();
        match self.preview.as_ref().and_then(|(_, view)| view.as_ref()) {
            Some(view) => {
                for line in lines(view) {
                    ui.label(RichText::new(line).color(p.text));
                }
            }
            None => {
                ui.label(RichText::new("Select the hits to repeat first.").color(p.muted));
            }
        }
    }
}

fn counted(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

fn lines(view: &RepeatView) -> Vec<String> {
    let clock = |ms: f64| crate::transport::clock(ms.round());
    let mut lines = vec![
        format!("First copy starts at {} (bar {}).", clock(view.preview.first_ms), view.first_bar),
        format!("Last copy ends at {}.", clock(view.preview.last_ms)),
    ];
    let Some(counts) = view.preview.counts else {
        lines.push("Large selection. Repeat will skip any hits that overlap.".into());
        return lines;
    };
    if counts.added == 0 {
        lines.push("All copies overlap existing hits. Try another gap.".into());
        return lines;
    }
    let hitnormals = if counts.hitnormals == 0 { String::new() } else { format!(" and {}", counted(counts.hitnormals, "hitnormal", "hitnormals")) };
    lines.push(format!("Adds {}{hitnormals}.", counted(counts.added, "new hit", "new hits")));
    if counts.skipped > 0 {
        lines.push(format!("Skips {} already there.", counted(counts.skipped, "hit that is", "hits that are")));
    }
    lines
}
