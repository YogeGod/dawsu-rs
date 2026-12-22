//! Expected hitsound state builder for read-back verification of compiled Save outputs.

use crate::refusals;
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::{Decompiled, Hitsounds, decompile};
use dawsu_osu_format::{LineId, OsuFile};
use std::collections::{BTreeSet, HashMap};

/// Builds the expected hitsound state for read-back verification of a compiled Save output.
pub(crate) fn build_verify_expected(
    compile_base: &OsuFile,
    effective: &Hitsounds,
    hs: bool,
    created_circles: &std::collections::BTreeMap<i64, LineId>,
    removed_circles: &BTreeSet<LineId>,
    mix_target: Option<&Hitsounds>,
    folder_files: &[String],
) -> Result<Hitsounds, String> {
    let mut base_file = compile_base.clone();
    let mut created_lines: Vec<(i64, LineId)> = Vec::new();
    if hs {
        for &line in removed_circles {
            base_file.remove_hit_object(line).map_err(|error| format!("Save verification could not model removed circle: {}.", refusals::line(&error)))?;
        }
        for &time in created_circles.keys() {
            let line = base_file.insert_hit_object(&format!("256,192,{time},1,0,0:0:0:0:"));
            created_lines.push((time, line));
        }
    }
    let mut expected = match decompile(&base_file, folder_files, &|| false, &mut |_, _| {}) {
        Decompiled::Done(h) => h,
        other => {
            return Err(format!("Save verification could not decompile base difficulty: {}", refusals::open(&other)));
        }
    };
    for b in effective.bodies().iter().filter(|b| b.is_changed()) {
        if let Some(i) = expected.bodies().iter().position(|t| t.object() == b.object()) {
            expected.set_body_state(i, b.state());
        }
    }
    let by_place: HashMap<dawsu_hitsounding::Place, dawsu_hitsounding::MomentId> =
        expected.moments().iter().enumerate().map(|(i, m)| (m.place(), dawsu_hitsounding::MomentId(i))).collect();
    for m in effective.moments().iter().filter(|m| m.is_changed() && m.place() != dawsu_hitsounding::Place::NoObject) {
        if let Some(&id) = by_place.get(&m.place()) {
            let hits: Vec<_> = m.hits().map(|lane| (lane.clone(), m.hit_volume(lane))).collect();
            expected.set_moment_state(id, m.volume(), hits);
        }
    }
    if hs && !created_lines.is_empty() {
        let groups = dawsu_hitsounding::hs::hs_groups(compile_base, effective);
        for &(time, line) in &created_lines {
            let Some(members) = groups.get(&time) else { continue };
            let Some(id) =
                expected.moments().iter().enumerate().find_map(|(i, m)| {
                    matches!(m.place(), dawsu_hitsounding::Place::Circle(obj) if obj.line() == line).then_some(dawsu_hitsounding::MomentId(i))
                })
            else {
                continue;
            };
            let layers: Vec<(SampleIdentity, i32)> =
                members.iter().map(|mid| effective.moment(*mid)).flat_map(|m| m.hits().map(|h| (h.clone(), m.hit_volume(h)))).collect();
            let volumes: BTreeSet<i32> = layers.iter().map(|(_, v)| dawsu_hitsounding::rules::saved_volume(*v)).collect();
            let lanes: BTreeSet<&SampleIdentity> = layers.iter().map(|(l, _)| l).collect();
            if !layers.is_empty() && volumes.len() == 1 && lanes.len() == layers.len() {
                expected.set_moment_state(id, layers[0].1, layers);
            }
        }
    }
    if let Some(mix_target) = mix_target {
        if expected.moments().len() != mix_target.moments().len() {
            return Err(format!(
                "Save verification stopped before writing: expected {} hit moments, but mix pass had {}.",
                expected.moments().len(),
                mix_target.moments().len(),
            ));
        }
        for (i, m) in mix_target.moments().iter().enumerate() {
            // The first pass already applied edits by place. HS circle insertions
            // and removals can shift every subsequent index in the mix pass.
            // Reusing an existing mix can leave the mix target unchanged.
            // Check the edited row in the aligned model, not the pre-insertion list.
            if m.is_changed() || expected.moments()[i].is_changed() {
                let id = dawsu_hitsounding::MomentId(i);
                let hits: Vec<_> = m.hits().map(|lane| (lane.clone(), m.hit_volume(lane))).collect();
                expected.set_moment_state(id, m.volume(), hits);
                // A slider start can have its mix already while the slider gets another volume.
                if m.is_changed() && !expected.moment(id).is_changed() {
                    expected.count_as_changed(id);
                }
            }
        }
    }
    Ok(expected)
}
