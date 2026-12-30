//! A version line, one JSON manifest line, then the original sample bytes in manifest order.
//! Keep binary data out of JSON so input size bounds also bound audio allocations.
use super::*;
use crate::{
    drums::{read_dawsudrum, write_dawsudrum},
    rules::{lane_identity, project_lane_key},
};
use dawsu_foundation::digest::sha256_hex;
use serde::{Deserialize, Serialize};

const MAGIC: &[u8] = b"dawsukit/1\n";
const MAX_HEADER: usize = MAX_KIT_BYTES - MAX_AUDIO_TOTAL;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    name: String,
    map: String,
    rows: Vec<Assignment>,
    silent_by_drum: bool,
    audio: Vec<(String, usize, String)>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Assignment {
    id: String,
    lane: Option<Binding>,
    default: Option<String>,
    silent: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    identity: String,
    slot: Option<String>,
    file: Option<String>,
}

pub fn encode(kit: &DrumKit) -> Result<Vec<u8>, String> {
    validate(kit)?;
    let manifest = Manifest {
        name: kit.name.clone(),
        map: write_dawsudrum(&kit.map).map_err(|e| e.to_string())?,
        rows: kit
            .map
            .rows
            .iter()
            .map(|r| Assignment {
                id: r.id.clone(),
                lane: kit.lanes.get(&r.id).map(|l| Binding {
                    identity: project_lane_key(&l.identity),
                    slot: l.slot.as_ref().map(project_lane_key),
                    file: l.file.clone(),
                }),
                default: kit.defaults.get(&r.id).cloned(),
                silent: kit.silent_rows.contains(&r.id),
            })
            .collect(),
        silent_by_drum: kit.silent_by_drum,
        audio: kit.audio.iter().map(|(n, b)| (n.clone(), b.len(), sha256_hex(b))).collect(),
    };
    let mut out = MAGIC.to_vec();
    serde_json::to_writer(&mut out, &manifest).map_err(|e| e.to_string())?;
    out.push(b'\n');
    if out.len() > MAX_HEADER {
        return Err("Drum Kit metadata is too large.".into());
    }
    for bytes in kit.audio.values() {
        out.extend_from_slice(bytes)
    }
    Ok(out)
}

fn identity(key: String) -> Result<SampleIdentity, String> {
    lane_identity(&key).filter(|id| project_lane_key(id) == key).ok_or_else(|| "Invalid Drum Kit lane.".into())
}

pub fn decode(bytes: &[u8]) -> Result<DrumKit, String> {
    if bytes.len() > MAX_KIT_BYTES {
        return Err("Drum Kit file is too large.".into());
    }
    let body = bytes.strip_prefix(MAGIC).ok_or("Unsupported Drum Kit file or version.")?;
    let end = body.iter().take(MAX_HEADER - MAGIC.len()).position(|&b| b == b'\n').ok_or("Missing or oversized Drum Kit metadata.")?;
    let mut samples = &body[end + 1..];
    let m: Manifest = serde_json::from_slice(&body[..end]).map_err(|e| format!("Invalid Drum Kit metadata: {e}"))?;
    let map = read_dawsudrum(&m.map).map_err(|e| e.to_string())?;
    if m.rows.len() != map.rows.len() || m.audio.len() > MAX_AUDIO || samples.len() > MAX_AUDIO_TOTAL || !map.audio.is_empty() {
        return Err("Invalid Drum Kit rows or audio size.".into());
    }
    let mut kit = DrumKit {
        name: m.name,
        map,
        lanes: BTreeMap::new(),
        audio: BTreeMap::new(),
        defaults: BTreeMap::new(),
        silent_by_drum: m.silent_by_drum,
        silent_rows: BTreeSet::new(),
    };
    for (row, a) in kit.map.rows.iter().zip(m.rows) {
        if row.id != a.id {
            return Err("Drum Kit assignments do not match the drum rows.".into());
        }
        if let Some(l) = a.lane {
            kit.lanes.insert(a.id.clone(), KitLane { identity: identity(l.identity)?, slot: l.slot.map(identity).transpose()?, file: l.file });
        }
        if let Some(choice) = a.default {
            kit.defaults.insert(a.id.clone(), choice);
        }
        if a.silent {
            kit.silent_rows.insert(a.id);
        }
    }
    for (name, len, digest) in m.audio {
        if len > MAX_AUDIO_BYTES || len > samples.len() || kit.audio.contains_key(&name) {
            return Err("Invalid Drum Kit audio entry.".into());
        }
        let (data, rest) = samples.split_at(len);
        if sha256_hex(data) != digest {
            return Err(format!("Damaged Drum Kit sample: {name}"));
        }
        kit.audio.insert(name, data.to_vec());
        samples = rest;
    }
    if !samples.is_empty() {
        return Err("Unexpected data after Drum Kit audio.".into());
    }
    validate(&kit)?;
    Ok(kit)
}
