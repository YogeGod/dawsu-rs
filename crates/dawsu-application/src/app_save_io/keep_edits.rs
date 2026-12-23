//! "Keep my edits": puts the unsaved hits on the version of the map that osu! saved meanwhile
//! (`live_sync_merge`), and says what became of them. Nothing is written until the next Save.

use crate::Application;

/// "Keep my edits" was pressed, and the new version is being read. It only counts for this
/// `document_generation`: another map, a reload or a merge ends it.
pub(crate) struct KeepEdits {
    generation: u64,
    /// The sliders, by when they start, whose unsaved sound may go ([`LostSliders`]).
    without: Vec<f64>,
}

/// Unsaved slider sounds that have no slider in the new version. Nothing is merged before the
/// answer. The question ends like [`KeepEdits`].
pub(crate) struct LostSliders {
    generation: u64,
    times: Vec<f64>,
}

/// The question about them for the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeepEditsQuestion {
    pub sliders: usize,
    /// When they start, in words.
    pub times: String,
}

/// How many times the question names before it only counts the rest.
const NAMED: usize = 5;

/// What a merge says about itself.
#[derive(Default)]
pub(crate) struct Merged {
    pub(crate) both: usize,
    /// The times of the hits whose object is gone.
    pub(crate) loose: Vec<f64>,
    pub(crate) gone: usize,
    pub(crate) nothing_left: bool,
}

impl Merged {
    pub(crate) fn done(&self) -> &'static str {
        if self.nothing_left { "The new version already has all your edits." } else { "Your edits are on the new version now. Save to write them." }
    }

    pub(crate) fn with_counts(&self, mut text: String) -> String {
        match self.both {
            0 => {}
            1 => text.push_str(" 1 hit was changed in both. Yours is kept."),
            n => text.push_str(&format!(" {n} hits were changed in both. Yours are kept.")),
        }
        let first = self.loose.first().map(|time| dawsu_sound_sets::links::clock(*time)).unwrap_or_default();
        match self.loose.len() {
            0 => {}
            1 => text.push_str(&format!(" 1 of your hits has no object any more. It stays at its old time, {first}.")),
            n => text.push_str(&format!(" {n} of your hits have no object any more. They stay at their old time, first at {first}.")),
        }
        match self.gone {
            0 => {}
            1 => text.push_str(" 1 saved hit went with an object that moved or is gone."),
            n => text.push_str(&format!(" {n} saved hits went with objects that moved or are gone.")),
        }
        text
    }
}

impl Application {
    /// osu! saved another version, and nothing else is going on or asked.
    pub fn can_keep_my_edits(&self) -> bool {
        self.doc_session.document.is_some()
            && self.doc_session.external_osu_changed
            && !(self.keeping_my_edits() || self.keep_edits_question().is_some())
            && !(self.is_busy() || self.is_mapset_busy() || self.is_stroke_open())
            && !(self.edit_disputed() || self.has_pending_open() || self.project_question().is_some())
            && !(self.save_review_pending() || self.save_problem_review_requested() || self.doc_session.revert_requested)
    }

    /// Reads the new version in the background and then puts the unsaved hits on it.
    pub fn keep_my_edits(&mut self) {
        if !self.can_keep_my_edits() {
            return;
        }
        self.start_keeping(Vec::new());
    }

    fn start_keeping(&mut self, without: Vec<f64>) {
        self.doc_session.keep_edits = Some(KeepEdits { generation: self.doc_session.document_generation, without });
        // Live Sync may be reading it already. That one is as good.
        self.spawn_live_sync_disk_parse();
        self.bump_view_revision();
    }

    fn lost_sliders(&self) -> Option<&LostSliders> {
        let open = self.doc_session.document.is_some();
        self.doc_session.lost_sliders.as_ref().filter(|lost| open && lost.generation == self.doc_session.document_generation)
    }

    pub fn keep_edits_question(&self) -> Option<KeepEditsQuestion> {
        let lost = self.lost_sliders()?;
        let mut times = lost.times.iter().take(NAMED).map(|time| dawsu_sound_sets::links::clock(*time)).collect::<Vec<_>>().join(", ");
        if lost.times.len() > NAMED {
            times.push_str(&format!(" and {} more", lost.times.len() - NAMED));
        }
        Some(KeepEditsQuestion { sliders: lost.times.len(), times })
    }

    /// `go_on` merges without the sounds that were asked about. Else nothing changes.
    pub fn answer_keep_edits(&mut self, go_on: bool) {
        let times = self.lost_sliders().map(|lost| lost.times.clone());
        self.doc_session.lost_sliders = None;
        self.bump_view_revision();
        // The file is read again: osu! may have saved it once more since.
        if let Some(times) = times.filter(|_| go_on) {
            self.start_keeping(times);
        }
    }

    /// The sliders, by when they start, whose unsaved sound the mapper gave up.
    pub(crate) fn given_up_sliders(&self) -> Vec<f64> {
        self.doc_session.keep_edits.as_ref().map(|keep| keep.without.clone()).unwrap_or_default()
    }

    /// `times`: the sliders that lose their unsaved sound. The merge has to wait.
    pub(crate) fn ask_about_sliders(&mut self, times: Vec<f64>) {
        self.doc_session.keep_edits = None;
        self.doc_session.lost_sliders = Some(LostSliders { generation: self.doc_session.document_generation, times });
        self.bump_view_revision();
    }

    /// A Save that was refused because osu! saved the map names the buttons of the notice.
    pub(super) fn show_notice_after(&mut self, error: &str) {
        self.doc_session.external_osu_changed |= error.starts_with(crate::document::DIFFICULTY_CHANGED);
    }

    /// The map on disk is the one that dawsu! has already.
    pub(crate) fn osu_version_is_known(&mut self) {
        self.doc_session.keep_edits = None;
        if std::mem::take(&mut self.doc_session.external_osu_changed) {
            self.shell.status = "The map on disk is as it was before. Your edits are kept.".into();
            self.bump_view_revision();
        }
    }

    /// The map on disk cannot be read. True when "Keep my edits" waited for it.
    pub(crate) fn osu_version_is_unreadable(&mut self) -> bool {
        let waited = self.keeping_my_edits();
        self.doc_session.keep_edits = None;
        if waited {
            self.shell.status = "The new version could not be read yet. Try again.".into();
            self.bump_view_revision();
        }
        waited
    }

    pub(crate) fn keeping_my_edits(&self) -> bool {
        self.doc_session.keep_edits.as_ref().is_some_and(|keep| keep.generation == self.doc_session.document_generation)
    }
}
