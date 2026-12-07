//! Bulk lane edits on the lane selection (P2-04 S2): a header's M / S / colour / remove applies to
//! every selected lane when the clicked lane is one of them, else to that lane only. Bulk remove
//! checks the history version once and removes every lane that may go in one undo step, so a lane
//! that cannot go (a slider lane, protected hitnormals) is skipped without leaving history open.

use crate::Application;
use crate::lane_edit::lane_label;
use dawsu_foundation::SampleIdentity;
use std::path::Path;

impl Application {
    /// The lanes a header action on `clicked` applies to.
    pub fn header_targets(&self, clicked: &SampleIdentity) -> Vec<SampleIdentity> {
        if self.is_lane_selected(clicked) { self.selected_lanes() } else { vec![clicked.clone()] }
    }

    /// M or S on a lane header ("mute" / "solo"): the clicked lane decides on or off for all.
    pub fn mix_from_header(&mut self, clicked: SampleIdentity, operation: &str) {
        let lanes = self.header_targets(&clicked);
        crate::presentation::mix_lanes(self, lanes, operation, Some(clicked));
    }

    /// M or S on a folded row of several lanes: the row's lanes plus, when any of them is
    /// selected, the whole lane selection. The row's first lane decides on or off for all.
    pub fn mix_row_from_header(&mut self, row: Vec<SampleIdentity>, operation: &str) {
        let Some(clicked) = row.first().cloned() else { return };
        let mut lanes = row;
        if lanes.iter().any(|lane| self.is_lane_selected(lane)) {
            for lane in self.selected_lanes() {
                if !lanes.contains(&lane) {
                    lanes.push(lane);
                }
            }
        }
        crate::presentation::mix_lanes(self, lanes, operation, Some(clicked));
    }

    /// Sample files dropped from the OS or the Media tab (P2-04 S6): the first replaces `replace`'s
    /// sample when given, the rest become lanes, all in one undo step. A file that fails is named
    /// in the status and the others still go in. The transaction is always closed.
    pub fn drop_samples(&mut self, expected_map: &Path, replace: Option<SampleIdentity>, files: &[std::path::PathBuf]) -> Result<(), String> {
        self.lane_edit_document(expected_map)?;
        let label = if files.len() == 1 { "Add sample".to_string() } else { format!("Add {} samples", files.len()) };
        self.document.as_mut().expect("open map was just validated").composer.history.begin(&label);
        let mut failed = Vec::new();
        let mut added = 0;
        for (i, file) in files.iter().enumerate() {
            let result = match (&replace, i) {
                (Some(lane), 0) => self.replace_lane_sample(expected_map, lane, file),
                _ => self.add_lane_from_file(expected_map, file).map(|_| ()),
            };
            match result {
                Ok(()) => added += 1,
                Err(why) => failed.push(format!("{} ({why})", file.file_name().unwrap_or_default().to_string_lossy())),
            }
        }
        if let Some(doc) = self.document.as_mut()
            && doc.composer.history.is_transaction_open()
        {
            doc.composer.history.commit();
        }
        if files.len() > 1 || !failed.is_empty() {
            let mut status = format!("Added {added} of {} samples.", files.len());
            if !failed.is_empty() {
                status.push_str(&format!(" Not added: {}.", failed.join(", ")));
            }
            self.status = status;
        }
        self.bump_view_revision();
        Ok(())
    }

    /// Removes `lanes` and their hits in one undo step, skipping (and naming in the status) the
    /// lanes that may not go. `expected_revision` is the history version the caller showed.
    pub fn delete_lanes(&mut self, expected_map: &Path, lanes: &[SampleIdentity], expected_revision: u64) -> Result<(), String> {
        let slot = self.active_lane_slot();
        let doc = self.lane_edit_document(expected_map)?;
        if doc.composer.history.version() != expected_revision {
            return Err("The hits changed before deletion. Review the lanes again".into());
        }
        let hits = doc.composer.hitsounds();
        let count = |lane: &SampleIdentity| hits.moments().iter().filter(|m| m.has_hit(lane)).count();
        let names: Vec<(SampleIdentity, String, usize)> =
            lanes.iter().map(|lane| (lane.clone(), lane_label(doc, hits.lane_slot(lane).unwrap_or(lane)), count(lane))).collect();
        let doc = self.document.as_mut().expect("open map was just validated");
        let skipped = doc.composer.delete_lanes(lanes);
        self.restore_active_lane(slot);
        let removed: Vec<_> = names.iter().filter(|(lane, ..)| !skipped.iter().any(|(s, _)| s == lane)).collect();
        let removed_hits: usize = removed.iter().map(|(.., n)| n).sum();
        let mut status = match removed.len() {
            0 => String::from("Removed no lanes."),
            1 => format!("Removed {} and {removed_hits} hits.", removed[0].1),
            n => format!("Removed {n} lanes and {removed_hits} hits."),
        };
        if !skipped.is_empty() {
            let named: Vec<String> = skipped
                .iter()
                .map(|(lane, why)| {
                    let name = names.iter().find(|(l, ..)| l == lane).map_or_else(String::new, |(_, n, _)| n.clone());
                    format!("{name} ({why})")
                })
                .collect();
            status.push_str(&format!(" Skipped {}.", named.join(", ")));
        }
        if !removed.is_empty() {
            status.push_str(" Undo restores them.");
        }
        self.status = status;
        self.bump_view_revision();
        Ok(())
    }
}
