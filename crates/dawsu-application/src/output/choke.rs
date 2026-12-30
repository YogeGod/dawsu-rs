//! One projection for the entire write, before matching and cycle filtering. The editor and
//! the original difficulty retain the authored rows. No target has to contain the stop hit.
use super::{Source, WritePlan};
use crate::{choke_bake, pending::Pending};
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::copy::{CopyOptions, MomentOutcome, range::in_range};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

type Remaps = BTreeMap<(usize, SampleIdentity), SampleIdentity>;

pub(super) struct Snapshot {
    pub(super) pending: Pending,
    pub(super) inputs: Vec<(PathBuf, String)>,
}

impl Snapshot {
    pub(super) fn new(source: &Source) -> Self {
        Self { pending: source.pending.clone(), inputs: Vec::new() }
    }
}

pub(crate) struct Prepared<'a> {
    original: &'a Source,
    projected: Option<Source>,
    remaps: Remaps,
    inputs: Vec<(PathBuf, String)>,
    claims: Option<choke_bake::Claims>,
}

impl Source {
    pub(crate) fn prepare_output(&self, cancel: &dyn Fn() -> bool) -> Result<Prepared<'_>, String> {
        let mut prepared = Prepared { original: self, projected: None, remaps: Remaps::new(), inputs: Vec::new(), claims: None };
        if self.hits.choke_rules().is_empty() {
            return Ok(prepared);
        }
        let root = self.path.parent().ok_or("Missing mapset folder")?;
        if let Some(baked) = choke_bake::prepare(&self.hits, &self.pending, root, cancel)? {
            let mut folder_files = self.folder_files.clone();
            folder_files.extend(baked.pending.files().map(|file| file.name.clone()));
            folder_files.sort();
            folder_files.dedup();
            prepared.projected = Some(Source {
                file: self.file.clone(),
                hits: baked.hits,
                path: self.path.clone(),
                folder_files,
                version: self.version,
                pending: baked.pending,
                export_index_schema: self.export_index_schema.clone(),
                exported_mixes: self.exported_mixes.clone(),
            });
            prepared.remaps = baked.remaps;
            prepared.inputs = baked.inputs;
            prepared.claims = Some(baked.claims);
        }
        Ok(prepared)
    }
}

impl Prepared<'_> {
    pub(crate) fn source(&self) -> &Source {
        self.projected.as_ref().unwrap_or(self.original)
    }

    pub(super) fn timed_originals(&self) -> BTreeMap<SampleIdentity, SampleIdentity> {
        let hits = &self.original.hits;
        let mut originals: BTreeMap<_, _> = self.remaps.iter().map(|((_, lane), variant)| (variant.clone(), lane.clone())).collect();
        // Keep the same identity when the pedal is absent or beyond the natural end.
        if !hits.choke_rules().is_empty() {
            for lane in hits.lanes() {
                if let SampleIdentity::File(name) = lane.plays_as()
                    && hits.choke_rules().contains_key(&name)
                {
                    originals.insert(lane.identity.clone(), lane.identity.clone());
                }
            }
        }
        originals
    }

    pub(super) fn selected(&self, lanes: &BTreeSet<SampleIdentity>) -> BTreeSet<SampleIdentity> {
        let mut selected = lanes.clone();
        selected.extend(self.remaps.iter().filter(|((_, lane), _)| lanes.contains(lane)).map(|(_, variant)| variant.clone()));
        selected
    }

    pub(super) fn copy_options(&self, options: &CopyOptions) -> Result<CopyOptions, String> {
        if options.copy_hitsounds
            && !options.copy_sample_sets
            && self.remaps.keys().any(|(i, lane)| {
                matches!(lane, SampleIdentity::Standard { .. })
                    && options.range.is_none_or(|range| in_range(range, self.original.hits.moments()[*i].time().ms()))
            })
        {
            return Err("Turn on copying sample sets and indexes to keep shortened hits.".into());
        }
        let mut copy = options.clone();
        if let Some(lanes) = &options.silent_lanes {
            copy.silent_lanes = Some(self.selected(lanes));
        }
        Ok(copy)
    }

    pub(crate) fn finish(self, mut plan: WritePlan) -> Result<WritePlan, String> {
        if self.projected.is_some() {
            self.check_landings(&mut plan)?;
            let snapshot = plan.pending_snapshot.as_mut().ok_or("Missing sample snapshot for shortened hits.")?;
            snapshot.inputs.extend(self.inputs);
            // Staged files now own their bytes. Release temporary names here on the worker,
            // and check for intervening claims under the writer lock at publication.
            drop(self.claims);
        }
        Ok(plan)
    }

    /// Merge normally deduplicates nearby copies of one lane. Two different cut lengths
    /// on that lane would now sound twice, with no way to choose the intended duration.
    fn check_landings(&self, plan: &mut WritePlan) -> Result<(), String> {
        if self.remaps.is_empty() {
            return Ok(());
        }
        let mut originals = HashMap::new();
        for ((i, lane), variant) in &self.remaps {
            let at = self.original.hits.moments()[*i].time().ms().to_bits();
            if originals.insert((at, variant), lane).is_some_and(|other| other != lane) {
                return Err("Two rows share a shortened sample at the same time. Give them separate samples before exporting.".into());
            }
        }
        for (path, reports) in &mut plan.moments {
            let mut landed = HashMap::new();
            for report in reports.iter() {
                let at = report.source_time.ms();
                for lane in &report.lanes {
                    let original = originals.get(&(at.to_bits(), lane)).copied();
                    let conflict = match report.outcome {
                        MomentOutcome::Matched { target_place, .. } => {
                            landed.insert((target_place, original.unwrap_or(lane)), (at, lane)).is_some_and(|(previous, other)| previous != at && other != lane)
                        }
                        MomentOutcome::DisplacedByLaterMoment { .. } | MomentOutcome::DoesNotFit { .. } => original.is_some(),
                        _ => false,
                    };
                    if conflict {
                        return Err(format!(
                            "{} cannot keep the shortened hit at {at:.0} ms. Check the target objects and match tolerance.",
                            super::plan::display_file_name(path)
                        ));
                    }
                }
            }
            // Review shows the source timeline and must still find its authored drum names.
            for report in reports {
                for lane in &mut report.lanes {
                    if let Some(original) = originals.get(&(report.source_time.ms().to_bits(), &*lane)) {
                        *lane = (*original).clone();
                    }
                }
            }
        }
        Ok(())
    }
}

impl WritePlan {
    /// Direct Export owns the shortened files it creates, as it does its mixes. A pending
    /// drum assignment or imported sample still belongs to the mapper.
    pub(crate) fn export_samples(&self) -> impl Iterator<Item = &crate::mixes::StagedMix> {
        self.mixes.iter().chain(self.pending.iter().filter(|sample| {
            let Some(name) = sample.path.file_name().and_then(|n| n.to_str()) else { return false };
            self.pending_snapshot.as_ref().is_some_and(|s| s.pending.variants.contains(&name.to_ascii_lowercase()))
        }))
    }
}
