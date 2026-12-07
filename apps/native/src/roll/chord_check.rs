//! The chord resolver's check list: notes 1-2 ms off the snap and the same sound twice in a
//! chord, each with its time as a jump button. Report only: a row moves the playhead, selects
//! the row's track and scrolls its pitch into view, never the notes.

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
/// It counts rows, not notes: one doubled row stands for two or more notes.
pub fn banner(chords: &str, checks: usize) -> String {
    let found = match checks {
        0 => return chords.to_owned(),
        1 => "1 thing to check".to_owned(),
        n => format!("{n} things to check"),
    };
    if chords.is_empty() { found } else { format!("{chords} · {found}") }
}

/// What a row says is wrong, without the time, naming the pitch as the chord title does (`C#4`).
pub fn row_text(row: &ChordCheckRow) -> String {
    let name = crate::keysounds::pitch_name(row.pitch);
    if row.doubled {
        format!("{name} plays {} times on one object", row.count)
    } else {
        let side = if row.offset_ms > 0 { "after" } else { "before" };
        format!("{name} is {} ms {side} its object", row.offset_ms.unsigned_abs())
    }
}

/// The time a row shows, as osu!'s editor writes it (`00:01:001`).
pub fn row_time(ms: f64) -> String {
    crate::transport::clock(ms).replacen('.', ":", 1)
}

/// The list itself, under its own heading; returns the row whose time was clicked.
pub fn list(ui: &mut egui::Ui, rows: &[ChordCheckRow]) -> Option<ChordCheckRow> {
    if rows.is_empty() {
        return None;
    }
    let p = crate::theme::palette();
    let mut clicked = None;
    ui.separator();
    ui.label(RichText::new(heading(rows.len())).size(12.0).family(crate::theme::semi_family()).color(p.text));
    egui::ScrollArea::vertical().id_salt("ks-chord-check").max_height(160.0).show(ui, |ui| {
        for row in rows {
            ui.horizontal_wrapped(|ui| {
                if ui.link(RichText::new(row_time(row.time_ms)).size(11.5).monospace()).on_hover_text("Jump to this time").clicked() {
                    clicked = Some(row.clone());
                }
                let tone = if row.doubled { p.warning } else { p.secondary };
                ui.label(RichText::new(format!("{}: {}", row.track, row_text(row))).size(11.5).color(tone));
            });
        }
    });
    clicked
}

/// The check list's heading, so its rows read apart from the chord resolver above.
pub fn heading(rows: usize) -> String {
    format!("Things to check ({rows})")
}

/// A row's jump: moves the playhead, selects the row's track when no other track has its name,
/// and scrolls the roll so the row's pitch shows. Never moves a note.
pub(super) fn jump(roll: &mut super::Roll, app: &mut Application, row: &ChordCheckRow) {
    app.seek(row.time_ms);
    let ids: Vec<u64> = roll.summary.iter().flat_map(|s| s.tracks.iter()).filter(|t| t.name == row.track).map(|t| t.id).collect();
    if let [id] = ids[..]
        && roll.track_id() != Some(id)
    {
        roll.run(app, super::Ask::SelectTrack(id));
    }
    roll.reveal = Some(row.pitch);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_banner_counts_chords_and_checks() {
        assert_eq!(banner("", 0), "");
        assert_eq!(banner("2 chords to resolve", 0), "2 chords to resolve");
        assert_eq!(banner("", 1), "1 thing to check");
        assert_eq!(banner("1 chord to resolve", 3), "1 chord to resolve · 3 things to check");
        assert_eq!(heading(3), "Things to check (3)");
    }

    #[test]
    fn rows_name_the_pitch_like_the_chord_title() {
        let row = |pitch, offset_ms, count, doubled| ChordCheckRow { time_ms: 1000.0, track: "Piano".into(), pitch, offset_ms, count, doubled };
        assert_eq!(row_text(&row(61, 1, 1, false)), "C#4 is 1 ms after its object");
        assert_eq!(row_text(&row(72, -2, 1, false)), "C5 is 2 ms before its object");
        assert_eq!(row_text(&row(60, 0, 2, true)), "C4 plays 2 times on one object");
        assert_eq!(crate::keysounds::format_chord_pitches(&[61]), "C#4", "title and rows share one notation");
    }

    #[test]
    fn a_row_shows_its_time_to_the_ms() {
        assert_eq!(row_time(1001.0), "00:01:001");
        assert_eq!(row_time(61_998.0), "01:01:998");
    }
}
