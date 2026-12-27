//! Files that go on a file row under a name the mapper knows. The row takes its automatic name from
//! the file it plays, so the name also survives Undo, Save and a restart without being stored apart.

use crate::lane_edit::StagedSample;
use crate::presentation::original_name_unknown;
use crate::{Application, Document};
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{LaneSource, rules::read_sample_file_name};

impl Application {
    /// `stage_backing` for a file row: the new file is called `stem`, with a number when the mapset
    /// already has a file of that name.
    pub(super) fn stage_backing_named(&mut self, stem: &str, staged: StagedSample) -> Result<SampleIdentity, String> {
        let document = self.doc_session.document.as_ref().ok_or("Open a difficulty first.")?;
        let (name, _) = crate::layers::create_custom_file_name(document, stem, &staged.ext, &staged.bytes)?;
        let lane = read_sample_file_name(&name).unwrap_or_else(|| SampleIdentity::File(name.clone()));
        self.add_new_sound(&name, &staged.bytes)?;
        self.register_samples(vec![(name, staged.clip)], false);
        // As in `stage_backing`: the file itself is no row of its own. The name is one no row has in
        // any state Undo or Redo can reach, so this hides no row the mapper sees.
        let document = self.doc_session.document.as_mut().expect("open document");
        document.composer.history.update_external(|hits| hits.set_lane_hidden(&lane, true));
        Ok(lane)
    }

    /// What an edited version of the sound on `lane` is called: the name of the file it plays.
    /// `None` when that file has no name worth keeping.
    pub(super) fn version_stem(&self, lane: &SampleIdentity) -> Option<String> {
        let document = self.document()?;
        let LaneSource::File(file) = &document.composer.hitsounds().lane(lane)?.source else { return None };
        if original_name_unknown(file) {
            return None;
        }
        let name = file.rsplit(['/', '\\']).next()?;
        let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        Some(first_version(document, stem).unwrap_or(stem).to_owned())
    }
}

/// "snare" for "snare-2" while the mapset has a "snare", so versions count on instead of becoming
/// "snare-2-2".
fn first_version<'a>(document: &Document, stem: &'a str) -> Option<&'a str> {
    let (first, number) = stem.rsplit_once('-')?;
    number.parse::<u32>().ok().filter(|&n| n >= 2)?;
    let is_first = |file: &str| file.rsplit_once('.').is_some_and(|(other, _)| other.eq_ignore_ascii_case(first));
    let lanes = document.composer.hitsounds().lanes();
    lanes.iter().any(|lane| matches!(&lane.source, LaneSource::File(file) if is_first(file))).then_some(first)
}
