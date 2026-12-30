//! Reserve the original choices first. Claims then follow drum order, with physical
//! files taking priority over independent logical slots. Aliases share a claim.
use super::*;
use crate::{
    drums_kits::{osu_lane_key, osu_lane_of_key},
    rules::{lane_name, read_sample_file_name},
};
use dawsu_foundation::{CustomIndex, digest::sha256_hex};

fn stem(name: &str) -> String {
    let lower = name.to_lowercase();
    for ext in [".wav", ".ogg", ".mp3"] {
        if let Some(base) = lower.strip_suffix(ext) {
            return base.into();
        }
    }
    lower
}

fn key(id: &SampleIdentity) -> String {
    match id {
        SampleIdentity::File(n) => stem(n),
        SampleIdentity::Standard { index, .. } if index.get() == 0 => format!("skin|{}", lane_name(id)),
        _ => lane_name(id),
    }
}

fn indexed(id: &SampleIdentity, indexes: &BTreeSet<u32>) -> bool {
    matches!(id,SampleIdentity::Standard{index,..} if index.get()!=0 && indexes.contains(&index.get()))
}

struct Claims<'a> {
    indexes: &'a BTreeSet<u32>,
    // Busy includes destination reservations and claims made so far. Protected
    // also includes choices that a later incoming row has yet to claim.
    busy: BTreeSet<String>,
    protected: BTreeSet<String>,
}

impl Claims<'_> {
    fn take(&mut self, id: &SampleIdentity) -> bool {
        !indexed(id, self.indexes) && self.busy.insert(key(id))
    }

    fn replacement(&mut self, id: &SampleIdentity, reusable: impl Fn(&SampleIdentity) -> bool) -> Result<SampleIdentity, String> {
        let range = match id {
            SampleIdentity::Standard { .. } => 2..=99,
            SampleIdentity::File(_) => 2..=9999,
        };
        for n in range {
            let next = match id {
                SampleIdentity::Standard { set, sound, .. } => SampleIdentity::Standard { set: *set, sound: *sound, index: CustomIndex::new(n) },
                SampleIdentity::File(name) => {
                    let (base, ext) = name.rsplit_once('.').ok_or("Missing sample extension.")?;
                    let name = format!("{base}-{n}.{ext}");
                    if !safe_leaf(&name) {
                        break;
                    }
                    SampleIdentity::File(name)
                }
            };
            if !self.protected.contains(&key(&next)) && (self.take(&next) || reusable(&next)) {
                self.protected.insert(key(&next));
                return Ok(next);
            }
        }
        Err(format!("No free number for {}.", lane_name(id)))
    }
}

fn physical(name: &str) -> SampleIdentity {
    read_sample_file_name(name).unwrap_or_else(|| SampleIdentity::File(name.into()))
}

fn allocate_files(kit: &DrumKit, occupied: &Occupancy, claims: &mut Claims<'_>, out: &mut KitPlan) -> Result<BTreeMap<String, String>, String> {
    let mut existing = BTreeMap::<_, Vec<_>>::new();
    for (name, digest) in &occupied.files {
        existing.entry(stem(name)).or_default().push((name, digest));
    }
    let mut names = BTreeMap::new();
    for row in &kit.map.rows {
        let Some(name) = kit.lanes.get(&row.id).and_then(|l| l.file.as_ref()) else { continue };
        if names.contains_key(name) {
            continue;
        }
        let id = physical(name);
        let digest = sha256_hex(&kit.audio[name]);
        let ext = name.rsplit_once('.').unwrap().1;
        // A second load can reach the same renumbered sample the first import
        // left in the active kit. Never take another row's slot or another encoding.
        let identical = |candidate: &SampleIdentity| {
            let [(actual, hash)] = existing.get(&key(candidate))?.as_slice() else { return None };
            (actual.rsplit_once('.')?.1.eq_ignore_ascii_case(ext) && **hash == digest).then_some(*actual)
        };
        let dest = if let Some(actual) = identical(&id).filter(|actual| actual.eq_ignore_ascii_case(name)) {
            out.reuse.insert(actual.clone());
            actual.clone()
        } else if claims.take(&id) {
            name.clone()
        } else {
            let next = claims.replacement(&id, |next| identical(next).is_some())?;
            let target = if let Some(actual) = identical(&next) {
                out.reuse.insert(actual.clone());
                actual.clone()
            } else {
                match next {
                    SampleIdentity::File(n) => n,
                    _ => format!("{}.{ext}", lane_name(&next)),
                }
            };
            out.changes.push(format!("{}: {name} → {target}", row.name));
            target
        };
        names.insert(name.clone(), dest);
    }
    for (src, data) in std::mem::take(&mut out.kit.audio) {
        if out.kit.audio.insert(names[&src].clone(), data).is_some() {
            return Err("Two samples target the same file.".into());
        }
    }
    Ok(names)
}

fn claim(id: &SampleIdentity, claims: &mut Claims<'_>, changes: &mut Vec<String>, row: &str) -> Result<SampleIdentity, String> {
    if claims.take(id) {
        return Ok(id.clone());
    }
    let next = claims.replacement(id, |_| false)?;
    changes.push(format!("{row}: {} → {}", osu_lane_key(id).unwrap_or_else(|| lane_name(id)).trim_start_matches("Skin|"), lane_name(&next)));
    Ok(next)
}

fn remap_key(k: &mut String, old: &KitLane, new: &KitLane) {
    let target = osu_lane_of_key(k);
    if let (Some(before), Some(after)) = (&old.slot, &new.slot)
        && before != after
        && (target.as_ref() == Some(before) || k.strip_prefix("BeatmapFile|").is_some_and(|n| stem(n) == key(before)))
    {
        *k = osu_lane_key(after).unwrap_or_else(|| format!("BeatmapFile|{}", lane_name(after)));
    } else if old.file != new.file
        && let (Some(before), Some(after)) = (&old.file, &new.file)
        && k.strip_prefix("BeatmapFile|").is_some_and(|n| stem(n) == stem(before))
    {
        *k = format!("BeatmapFile|{after}");
    } else if old.identity != new.identity
        && target.as_ref() == Some(&old.identity)
        && let Some(next) = osu_lane_key(&new.identity)
    {
        *k = next;
    }
}

fn compatible_remap(slot: &SampleIdentity, prior: &SampleIdentity) -> bool {
    matches!(
        (slot, prior),
        (SampleIdentity::Standard { set, sound, .. }, SampleIdentity::Standard { set: other_set, sound: other_sound, index })
            if set == other_set && sound == other_sound && (2..=99).contains(&index.get())
    )
}

pub fn plan(kit: &DrumKit, occupied: &Occupancy) -> Result<KitPlan, String> {
    validate(kit)?;
    let mut claims = Claims {
        indexes: &occupied.indexes,
        busy: occupied.files.keys().map(|n| stem(n)).chain(occupied.reserved.iter().map(key)).collect(),
        protected: kit.audio.keys().map(|n| stem(n)).collect(),
    };
    // Reserve all binding targets. A numbered skin can keep its own remap only
    // when no file, timing bank, independent reservation or second binding claims it.
    let mut exclusive = BTreeSet::new();
    for target in occupied.bindings.values() {
        if claims.take(target) {
            exclusive.insert(key(target));
        } else {
            exclusive.remove(&key(target));
        }
    }
    for lane in kit.lanes.values() {
        if lane.file.is_none() && matches!(lane.identity, SampleIdentity::Standard { index, .. } if index.get()==0) {
            // A skin reference has no file to claim in allocate_files.
            claims.busy.insert(key(&lane.identity));
        }
        claims.protected.insert(key(&lane.identity));
        claims.protected.extend(lane.slot.iter().map(key));
    }
    claims.protected.extend(kit.map.rows.iter().filter_map(|r| osu_lane_of_key(r.slot.as_deref()?)).map(|id| key(&id)));
    let mut out = KitPlan { kit: kit.clone(), changes: Vec::new(), reuse: BTreeSet::new() };
    // Numbered Skin keys ask for a missing file. Claim that absence before
    // inserting any files, so the receiving map still plays the skin.
    let mut fallbacks = BTreeMap::new();
    for row in &kit.map.rows {
        let Some(lane) = kit.lanes.get(&row.id) else { continue };
        if lane.file.is_none() && matches!(lane.identity, SampleIdentity::Standard { index, .. } if index.get()!=0) && !fallbacks.contains_key(&lane.identity) {
            fallbacks.insert(&lane.identity, claim(&lane.identity, &mut claims, &mut out.changes, &row.name)?);
        }
    }
    let names = allocate_files(kit, occupied, &mut claims, &mut out)?;
    let mut bindings = BTreeMap::new();
    let mut slots = BTreeMap::new();
    for row in &mut out.kit.map.rows {
        let Some(old) = kit.lanes.get(&row.id) else { continue };
        let new = out.kit.lanes.get_mut(&row.id).unwrap();
        if let Some(done) = bindings.get(&old.identity) {
            *new = KitLane::clone(done);
        } else {
            if let Some(src) = &old.file {
                let dest = &names[src];
                new.file = Some(dest.clone());
                new.identity = if key(&old.identity) == stem(src) {
                    match old.identity {
                        SampleIdentity::File(_) => SampleIdentity::File(dest.clone()),
                        _ => physical(dest),
                    }
                } else {
                    claim(&old.identity, &mut claims, &mut out.changes, &row.name)?
                };
            }
            if let Some(id) = fallbacks.get(&old.identity) {
                new.identity = id.clone();
            }
            if let Some(slot) = &old.slot {
                // Multiple distinct backing lanes may intentionally fill one logical slot.
                // Keep their identities separate but move the slot only once as a group.
                let mapped = match slots.entry(slot) {
                    std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                    std::collections::btree_map::Entry::Vacant(entry) => {
                        let prior = occupied.bindings.get(&new.identity);
                        let mapped = match prior {
                            Some(id) if id == slot => slot.clone(),
                            Some(id)
                                if (new.file.as_ref().is_some_and(|name| out.reuse.contains(name))
                                    || (fallbacks.contains_key(&old.identity) && exclusive.contains(&key(id))))
                                    && compatible_remap(slot, id)
                                    && claims.protected.insert(key(id)) =>
                            {
                                out.changes.push(format!("{}: {} → {}", row.name, lane_name(slot), lane_name(id)));
                                id.clone()
                            }
                            _ => claim(slot, &mut claims, &mut out.changes, &row.name)?,
                        };
                        entry.insert(mapped)
                    }
                };
                new.slot = Some(mapped.clone());
            }
            bindings.insert(old.identity.clone(), new.clone());
        }
        for k in row.lane.iter_mut().chain(&mut row.slot) {
            remap_key(k, old, new)
        }
    }
    validate(&out.kit)?;
    Ok(out)
}
