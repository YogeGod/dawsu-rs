//! Your changes stay (owner, 2026-12-23), through the Export window's own calls: what an Export
//! remembers, and what the next one does with it.

use super::left_out_tests::{SKIN, Set, difficulty, line, set};
use super::*;
use crate::export::last_export;
use crate::output::HitCounts;
use dawsu_foundation::safe_write::write_new;
use dawsu_hitsounding::volume_envelope::{CurveKind, VolumePoint};

const PLAIN: [&str; 3] = ["100,100,1000,1,0,0:0:0:0:", "100,100,2000,1,0,0:0:0:0:", "100,100,3000,1,0,0:0:0:0:"];
const CLAPS: [&str; 3] = ["256,192,1000,1,8,0:0:0:0:", "256,192,2000,1,8,0:0:0:0:", "256,192,3000,1,8,0:0:0:0:"];

/// [HS] with three claps, and [Easy] with `easy`.
fn claps_into(name: &str, easy: &[&str]) -> Set {
    set(name, &difficulty(0, "HS", SKIN, &CLAPS), &[("easy", difficulty(0, "Easy", SKIN, easy))], &[])
}

impl Set {
    fn options(&self) -> ExportOptions {
        ExportOptions { targets: self.targets.clone(), ..ExportOptions::default() }
    }

    fn export_with(&mut self, options: ExportOptions) {
        let id = self.preview_with(options);
        self.plan();
        self.write(id);
    }

    fn export(&mut self) {
        self.export_with(self.options());
    }

    /// The mapper changes the first difficulty in osu!.
    fn edit(&self, from: &str, to: &str) {
        let text = self.text(0);
        assert_eq!(text.matches(from).count(), 1, "{from} in {text}");
        write_new(&self.targets[0], text.replace(from, to).as_bytes()).unwrap();
    }

    /// The times of the changes that stay.
    fn kept(&self) -> Vec<f64> {
        self.plan().own[0].kept.iter().map(|change| change.time.ms()).collect()
    }

    /// The type field of the hit at `ms`: 8 for a clap.
    fn sound(&self, ms: u32) -> String {
        line(&self.text(0), &format!("100,100,{ms},")).split(',').nth(4).unwrap().to_owned()
    }

    fn record(&self) -> PathBuf {
        last_export::path(&self.app.shell.data_root, &self.targets[0]).unwrap()
    }

    fn remove_the_clap_at_2000(&self) {
        self.edit("100,100,2000,1,8,", "100,100,2000,1,0,");
    }
}

#[test]
fn a_clap_removed_in_the_other_difficulty_stays_away_and_is_counted() {
    let mut set = claps_into("own-removed-clap", &PLAIN);
    set.export();
    assert_eq!(set.app.status(), "Exported to 1 difficulty.");
    set.remove_the_clap_at_2000();
    let changed = set.text(0);
    for _ in 0..3 {
        let id = set.preview();
        assert_eq!((set.kept(), set.counts()), (vec![2000.0], vec![HitCounts { written: 2, kept: 1, ..HitCounts::default() }]));
        set.write(id);
        assert_eq!(set.text(0), changed, "byte for byte");
        assert_eq!(set.app.status(), "Nothing new to export. 1 difficulty already up to date. 1 change of yours kept.");
    }
}

#[test]
fn the_first_export_replaces_hitsounds_and_says_so_unless_the_mapper_keeps_them() {
    let own = ["100,100,1000,1,4,0:0:0:0:", PLAIN[1], PLAIN[2]];
    let mut set = claps_into("own-first", &own);
    set.preview();
    assert_eq!((set.plan().own[0].unknown, set.kept()), (1, vec![]));
    let keep = OwnChoices { keep_all: BTreeSet::from([set.targets[0].clone()]), ..OwnChoices::default() };
    let id = set.preview_with(ExportOptions { own: keep, ..set.options() });
    assert_eq!(set.kept(), [1000.0]);
    set.write(id);
    assert_eq!([1000, 2000, 3000].map(|ms| set.sound(ms)), ["4", "8", "8"]);
    // From now on dawsu! knows them, without the choice.
    set.export();
    assert_eq!([1000, 2000, 3000].map(|ms| set.sound(ms)), ["4", "8", "8"]);
    assert_eq!(set.record().parent().unwrap().read_dir().unwrap().count(), 1);

    let mut replaced = claps_into("own-first-replaced", &own);
    replaced.export();
    assert_eq!([1000, 2000, 3000].map(|ms| replaced.sound(ms)), ["8", "8", "8"]);
    replaced.preview();
    assert_eq!(replaced.plan().own[0].unknown, 0);
}

#[test]
fn a_change_given_to_the_export_stays_given() {
    for single in [true, false] {
        let mut set = claps_into(if single { "own-give-one" } else { "own-give-all" }, &PLAIN);
        set.export();
        set.remove_the_clap_at_2000();
        set.edit("100,100,3000,1,8,", "100,100,3000,1,0,");
        set.preview();
        assert_eq!(set.kept(), [2000.0, 3000.0]);
        let (easy, key) = (set.targets[0].clone(), set.plan().own[0].kept[0].key);
        let own = if single {
            OwnChoices { drop: BTreeMap::from([(easy, BTreeSet::from([key]))]), ..OwnChoices::default() }
        } else {
            OwnChoices { drop_all: BTreeSet::from([easy]), ..OwnChoices::default() }
        };
        set.export_with(ExportOptions { own, ..set.options() });
        let after = [2000, 3000].map(|ms| set.sound(ms));
        assert_eq!(after, if single { ["8", "0"] } else { ["8", "8"] });
        set.export();
        assert_eq!([2000, 3000].map(|ms| set.sound(ms)), after, "the next Export knows it");
    }
}

/// The record is no reason to refuse an Export.
#[test]
fn a_damaged_record_counts_as_the_first_export() {
    let mut set = claps_into("own-damaged", &PLAIN);
    set.export();
    set.remove_the_clap_at_2000();
    write_new(&set.record(), b"{\"version\":1").unwrap();
    set.preview();
    assert_eq!((set.kept(), set.plan().own[0].unknown), (vec![], 2));
    set.export();
    assert_eq!(set.sound(2000), "8");
    set.remove_the_clap_at_2000();
    set.preview();
    assert_eq!(set.kept(), [2000.0], "the new record is whole again");
}

#[test]
fn a_failed_write_puts_the_record_back() {
    let mut set = claps_into("own-failed", &PLAIN);
    let fail = set.app.shell.data_root.join("fail-manifest-commit");
    let failing = |set: &mut Set| {
        let id = set.preview();
        write_new(&fail, b"").unwrap();
        set.app.run_export(id).unwrap();
        wait_main(&mut set.app);
        assert!(set.app.export_status().write_error.is_some());
        std::fs::remove_file(&fail).unwrap();
    };
    failing(&mut set);
    assert!(!set.record().exists(), "there was none");
    set.export();
    set.remove_the_clap_at_2000();
    let (record, text) = (std::fs::read(set.record()).unwrap(), set.text(0));
    failing(&mut set);
    assert_eq!((std::fs::read(set.record()).unwrap(), set.text(0)), (record, text));
    set.preview();
    assert_eq!(set.kept(), [2000.0]);
}

/// Another program that changes a record between the check and the write stops the write.
#[test]
fn a_record_that_changed_since_the_check_stops_the_write() {
    let mut set = claps_into("own-record-changed", &PLAIN);
    set.export();
    let id = set.preview();
    write_new(&set.record(), b"other").unwrap();
    set.app.run_export(id).unwrap();
    wait_main(&mut set.app);
    assert_eq!(set.app.export_status().write_error, Some("The mapset folder changed in the meantime. Try again."));
}

#[test]
fn a_folder_of_its_own_and_the_new_hitsound_difficulty_leave_no_record() {
    let mut set = claps_into("own-no-record", &PLAIN);
    let elsewhere = Scratch::new("own-no-record-folder");
    let folder = elsewhere.path("only");
    let options = ExportOptions { write_mode: ExportWriteMode::HitsoundOnly, hitsound_only_dir: Some(folder), ..set.options() };
    set.export_with(options);
    assert!(!set.record().exists());
    set.export_with(ExportOptions { base: true, ..set.options() });
    let records = last_export::all(&set.app.shell.data_root, set.targets[0].parent().unwrap()).unwrap();
    assert_eq!(records, [set.record()], "only [Easy]");
}

/// The curve sets the volume at each Export, so a volume cannot be the mapper's too.
#[test]
fn with_a_volume_curve_the_sounds_stay_and_the_volume_follows() {
    let mut set = claps_into("own-curve", &PLAIN);
    set.export();
    let curve = VolumeEnvelope::new(vec![VolumePoint { time_ms: 0, volume: 50, curve: CurveKind::Step }]);
    set.app.shared_base_set_volume_envelope(None, curve).unwrap();
    set.edit(&line(&set.text(0), "100,100,2000,").to_owned(), "100,100,2000,1,0,0:0:0:30:");
    let mut lines = Vec::new();
    for _ in 0..3 {
        set.export();
        assert_eq!(set.sound(2000), "0");
        lines.push(line(&set.text(0), "100,100,2000,").to_owned());
    }
    assert!(!lines[0].contains(":30:"), "{lines:?}");
    assert_eq!(lines[1], lines[2], "it does not get quieter each time");
}

#[test]
fn revert_forgets_the_changes_and_undo_knows_them_again() {
    let mut set = claps_into("own-revert", &PLAIN);
    // The snapshot of the first open is what Revert goes back to.
    let deadline = Instant::now() + Duration::from_secs(10);
    while !set.app.has_original_snapshot() {
        set.app.poll();
        assert!(Instant::now() < deadline);
    }
    let first = set.text(0);
    set.export();
    let exported = set.text(0);
    set.remove_the_clap_at_2000();
    set.export();
    let (changed, record) = (set.text(0), std::fs::read(set.record()).unwrap());

    set.app.begin_preview_revert().unwrap();
    wait_main(&mut set.app);
    set.app.begin_revert_mapset(&[]).unwrap();
    wait_main(&mut set.app);
    assert_eq!((set.app.error(), set.text(0)), (None, first));
    assert!(!set.record().exists());
    set.export();
    assert_eq!(set.text(0), exported, "as the first Export");

    set.app.begin_undo_mapset_revert().unwrap();
    wait_main(&mut set.app);
    assert_eq!((set.app.error(), set.text(0)), (None, changed.clone()));
    assert_eq!(std::fs::read(set.record()).unwrap(), record);
    set.export();
    assert_eq!(set.text(0), changed);
}
