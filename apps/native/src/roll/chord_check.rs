//! The chord resolver's check list: notes 1-2 ms off the snap and the same sound twice in a
//! chord, each with its time as a jump button. Report only: a row only moves the playhead.

use dawsu_application::chord_check::ChordCheckRow;
use dawsu_application::{Application, ViewStateToken};
use eframe::egui::{self, RichText};

/// The last check, read again when the keysounds revision or the map's view state changes.
#[derive(Default)]
pub struct Checks {
    key: Option<(u64, ViewStateToken)>,
    pub rows: Vec<ChordCheckRow>,
}

impl Checks {
    /// Runs the check again only when the keysounds `revision` or the app's view state moved.
    pub fn update(&mut self, app: &Application, revision: u64) {
        let key = (revision, app.view_state_token());
        if self.key != Some(key) {
            self.key = Some(key);
            self.rows = app.keysound_chord_checks();
        }
    }
}

/// The footer banner text: chords to resolve and the check's findings, or empty for no banner.
pub fn banner(chords: &str, checks: usize) -> String {
    let found = match checks {
        0 => return chords.to_owned(),
        1 => "1 chord check".to_owned(),
        n => format!("{n} chord checks"),
    };
    if chords.is_empty() { found } else { format!("{chords} · {found}") }
}

/// The time a row shows, as osu!'s editor writes it (`00:01:001`).
pub fn row_time(ms: f64) -> String {
    crate::transport::clock(ms).replacen('.', ":", 1)
}

/// The list itself; a row's time moves the playhead there (never the notes).
pub fn list(ui: &mut egui::Ui, app: &mut Application, rows: &[ChordCheckRow]) {
    if rows.is_empty() {
        return;
    }
    let p = crate::theme::palette();
    ui.separator();
    ui.label(RichText::new(format!("Chord check ({})", rows.len())).size(12.0).family(crate::theme::semi_family()).color(p.text));
    egui::ScrollArea::vertical().id_salt("ks-chord-check").max_height(160.0).show(ui, |ui| {
        for row in rows {
            ui.horizontal_wrapped(|ui| {
                if ui.link(RichText::new(row_time(row.time_ms)).size(11.5).monospace()).on_hover_text("Jump to this time").clicked() {
                    app.seek(row.time_ms);
                }
                let tone = if row.doubled { p.warning } else { p.secondary };
                ui.label(RichText::new(format!("{}: {}", row.track, row.text)).size(11.5).color(tone));
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_banner_counts_chords_and_checks() {
        assert_eq!(banner("", 0), "");
        assert_eq!(banner("2 chords to resolve", 0), "2 chords to resolve");
        assert_eq!(banner("", 1), "1 chord check");
        assert_eq!(banner("1 chord to resolve", 3), "1 chord to resolve · 3 chord checks");
    }

    #[test]
    fn a_row_shows_its_time_to_the_ms() {
        assert_eq!(row_time(1001.0), "00:01:001");
        assert_eq!(row_time(61_998.0), "01:01:998");
    }
}
