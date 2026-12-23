//! `.dawsudrum` JSON, Cubase `.drm` XML, and base64 codecs for [`crate::drums`].

use crate::drums::{DrumAudio, DrumFileRefusal, DrumKind, DrumMap, DrumRow, MAX_DAWSUDRUM_BYTES, VALID_SNAP_DIVISORS, default_note};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashSet;

fn invalid(why: impl Into<String>) -> DrumFileRefusal {
    DrumFileRefusal::Invalid(why.into())
}

fn is_false(value: &bool) -> bool {
    !*value
}

// The file's JSON as System.Text.Json writes it: PascalCase names, nulls written out. Reading
// ignores unknown fields, as System.Text.Json does.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct MapJson {
    id: Option<String>,
    name: Option<String>,
    rows: Option<Vec<Option<RowJson>>>,
    #[serde(default = "no_audio")]
    audio: Option<Vec<Option<AudioJson>>>,
}

fn no_audio() -> Option<Vec<Option<AudioJson>>> {
    Some(Vec::new())
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RowJson {
    id: Option<String>,
    name: Option<String>,
    lane_key: Option<String>,
    slot_key: Option<String>,
    /// Outer `None`: the field is missing (the row takes its default note); `Some(None)`: null.
    #[serde(default, deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    midi_note: Option<Option<i64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    choke_group: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    input_note: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    midi_channel: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    strength: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    input_velocity: Option<[u8; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    snap_divisor: Option<i64>,
    #[serde(default, skip_serializing_if = "is_false")]
    muted: bool,
    /// The kit piece the row shares a lane with; a value this version cannot read is no piece.
    #[serde(default, deserialize_with = "piece", skip_serializing_if = "Option::is_none")]
    piece: Option<String>,
    /// Written only when it differs from the kind the row's name gives (older files have none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kind: Option<String>,
    /// The row's own `#rrggbb` color; none shows the kind's standard color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct AudioJson {
    lane_key: Option<String>,
    slot_key: Option<String>,
    bytes: Option<String>,
}

fn piece<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(serde_json::Value::deserialize(d)?.as_str().and_then(crate::drums_piece::clean_piece_name))
}

fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Option<i64>>, D::Error> {
    Option::<i64>::deserialize(d).map(Some)
}

/// Reads a portable `.dawsudrum` file's text, the files the old app wrote included, and checks it
/// as the old app does (invariant 10).
pub fn read_dawsudrum(text: &str) -> Result<DrumMap, DrumFileRefusal> {
    if text.len() > MAX_DAWSUDRUM_BYTES {
        return Err(DrumFileRefusal::TooLarge { limit_bytes: MAX_DAWSUDRUM_BYTES });
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let json: MapJson = serde_json::from_str(text)
        .map_err(|e| DrumFileRefusal::NotThisFormat(format!("this is not a drum map file (line {}, column {})", e.line(), e.column())))?;
    let missing = |what: &str| invalid(format!("the drum map has no {what}"));
    let rows = json
        .rows
        .ok_or_else(|| missing("rows"))?
        .into_iter()
        .map(|r| {
            let r = r.ok_or_else(|| missing("row"))?;
            let name = r.name.ok_or_else(|| missing("row name"))?;
            let midi_note = match r.midi_note {
                None => default_note(&name),
                Some(None) => None,
                Some(Some(n)) => {
                    Some(u8::try_from(n).ok().filter(|n| *n <= 127).ok_or_else(|| invalid(format!("row \"{name}\" has a MIDI note outside 0-127")))?)
                }
            };
            let input_note = match r.input_note {
                None => None,
                Some(n) => {
                    Some(u8::try_from(n).ok().filter(|n| *n <= 127).ok_or_else(|| invalid(format!("row \"{name}\" has an input MIDI note outside 0-127")))?)
                }
            };
            let midi_channel = match r.midi_channel {
                None => None,
                Some(ch) => Some(
                    u8::try_from(ch).ok().filter(|c| (1..=16).contains(c)).ok_or_else(|| invalid(format!("row \"{name}\" has a MIDI channel outside 1-16")))?,
                ),
            };
            let snap_divisor = match r.snap_divisor {
                None => None,
                Some(d) => Some(
                    u32::try_from(d)
                        .ok()
                        .filter(|d| VALID_SNAP_DIVISORS.contains(d))
                        .ok_or_else(|| invalid(format!("row \"{name}\" has an unsupported snap divisor")))?,
                ),
            };
            Ok(DrumRow {
                id: r.id.ok_or_else(|| missing("row id"))?,
                // A kind or color this version cannot read falls back to the standard one.
                kind: r.kind.as_deref().and_then(DrumKind::parse).unwrap_or_else(|| DrumKind::from_name(&name)),
                color: r.color.as_deref().and_then(crate::colors::normalize_hex_color),
                name,
                lane: r.lane_key,
                slot: r.slot_key,
                midi_note,
                choke_group: r.choke_group,
                input_note,
                midi_channel,
                strength: r.strength,
                input_velocity: r.input_velocity,
                snap_divisor,
                muted: r.muted,
                piece: r.piece,
            })
        })
        .collect::<Result<Vec<_>, DrumFileRefusal>>()?;
    let audio = json
        .audio
        .ok_or_else(|| missing("audio list"))?
        .into_iter()
        .map(|a| {
            let a = a.ok_or_else(|| missing("audio entry"))?;
            let (lane, slot) = (a.lane_key.ok_or_else(|| missing("audio lane"))?, a.slot_key.ok_or_else(|| missing("audio slot"))?);
            let bytes = a.bytes.as_deref().and_then(base64_decode).ok_or_else(|| invalid(format!("the audio for {lane} is not base64")))?;
            Ok(DrumAudio { lane, slot, bytes })
        })
        .collect::<Result<Vec<_>, DrumFileRefusal>>()?;
    let map = DrumMap { id: json.id.ok_or_else(|| missing("id"))?, name: json.name.ok_or_else(|| missing("name"))?, rows, audio };
    map.validate()?;
    Ok(map)
}

/// Writes a drum map as a portable `.dawsudrum` file's text, indented as the old app writes it.
/// Refuses a map the old app would refuse, so a written file always reads back.
pub fn write_dawsudrum(map: &DrumMap) -> Result<String, DrumFileRefusal> {
    map.validate()?;
    let json = MapJson {
        id: Some(map.id.clone()),
        name: Some(map.name.clone()),
        rows: Some(
            map.rows
                .iter()
                .map(|r| {
                    Some(RowJson {
                        id: Some(r.id.clone()),
                        name: Some(r.name.clone()),
                        lane_key: r.lane.clone(),
                        slot_key: r.slot.clone(),
                        midi_note: Some(r.midi_note.map(i64::from)),
                        choke_group: r.choke_group,
                        input_note: r.input_note.map(i64::from),
                        midi_channel: r.midi_channel.map(i64::from),
                        strength: r.strength,
                        input_velocity: r.input_velocity,
                        snap_divisor: r.snap_divisor.map(i64::from),
                        muted: r.muted,
                        piece: r.piece.clone(),
                        kind: (r.kind != DrumKind::from_name(&r.name)).then(|| r.kind.as_str().to_owned()),
                        color: r.color.clone(),
                    })
                })
                .collect(),
        ),
        audio: Some(
            map.audio
                .iter()
                .map(|a| Some(AudioJson { lane_key: Some(a.lane.clone()), slot_key: Some(a.slot.clone()), bytes: Some(base64_encode(&a.bytes)) }))
                .collect(),
        ),
    };
    let text = serde_json::to_string_pretty(&json).expect("a drum map always serialises");
    if text.len() > MAX_DAWSUDRUM_BYTES {
        return Err(DrumFileRefusal::TooLarge { limit_bytes: MAX_DAWSUDRUM_BYTES });
    }
    Ok(text)
}

// ---------------------------------------------------------------- Cubase .drm (Responsibility 20a)

const DRM_MAX_BYTES: usize = 16 * 1024 * 1024;

/// A child element such as `<int name="ONote" value="40"/>`.
fn named<'a, 'i>(node: roxmltree::Node<'a, 'i>, tag: &str, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
    node.children().find(|c| c.is_element() && c.tag_name().name() == tag && c.attribute("name") == Some(name))
}

fn items<'a, 'i>(node: roxmltree::Node<'a, 'i>) -> Vec<roxmltree::Node<'a, 'i>> {
    node.children().filter(|c| c.is_element() && c.tag_name().name() == "item").collect()
}

/// Builds a drum map from a Cubase `.drm` file's XML (ADR 0046):
/// rows in the `Order` list's order (or `Map` order when absent), keeping only named rows
/// (neither blank nor Cubase placeholder `Sound <position + 1>`), reading `ONote` (`midi_note`),
/// optional `INote` (`0..=127`), and optional 0-based `Channel` (`0..=15` -> `1..=16`; `-1` -> `None`).
pub fn read_drm(text: &str, fallback_name: &str, new_id: &mut dyn FnMut() -> String) -> Result<DrumMap, DrumFileRefusal> {
    if text.len() > DRM_MAX_BYTES {
        return Err(DrumFileRefusal::TooLarge { limit_bytes: DRM_MAX_BYTES });
    }
    let not_drm = |why: String| DrumFileRefusal::NotThisFormat(format!("this isn't a Cubase drum map: {why}"));
    // DTDs are refused (roxmltree's default), so no entity expands.
    let doc = roxmltree::Document::parse(text.strip_prefix('\u{feff}').unwrap_or(text)).map_err(|e| not_drm(e.to_string()))?;
    let root = doc.root_element();
    if root.tag_name().name() != "DrumMap" {
        return Err(not_drm("its root is not DrumMap".into()));
    }
    let list = |name: &str| named(root, "list", name);
    let map = items(list("Map").ok_or_else(|| not_drm("it has no Map list".into()))?);
    let order: Vec<usize> = match list("Order") {
        None => (0..map.len()).collect(),
        Some(o) => {
            let mut seen = HashSet::new();
            items(o)
                .iter()
                .map(|item| {
                    let pos = item.attribute("value").and_then(|v| v.trim().parse::<usize>().ok()).filter(|p| *p <= 127 && *p < map.len());
                    pos.filter(|p| seen.insert(*p)).ok_or_else(|| invalid("the Order list names a row that is not in the map, or one row twice"))
                })
                .collect::<Result<_, _>>()?
        }
    };
    let mut rows = Vec::new();
    for pos in order {
        let item = map[pos];
        let name = named(item, "string", "Name").and_then(|n| n.attribute("value")).unwrap_or("").trim();
        if name.is_empty() || name == format!("Sound {}", pos + 1) {
            continue;
        }
        let note = named(item, "int", "ONote")
            .and_then(|n| n.attribute("value"))
            .and_then(|v| v.trim().parse::<i32>().ok())
            .and_then(|n| u8::try_from(n).ok())
            .filter(|n| *n <= 127)
            .ok_or_else(|| invalid(format!("row \"{name}\" has no output note in 0-127")))?;
        let input_note = named(item, "int", "INote")
            .and_then(|n| n.attribute("value"))
            .and_then(|v| v.trim().parse::<i32>().ok())
            .and_then(|n| u8::try_from(n).ok())
            .filter(|n| *n <= 127);
        // Cubase `.drm` stores MIDI channel 0-based (0..=15 for ch 1..=16; -1 = Any).
        let midi_channel = named(item, "int", "Channel")
            .and_then(|n| n.attribute("value"))
            .and_then(|v| v.trim().parse::<i32>().ok())
            .filter(|ch| (0..=15).contains(ch))
            .map(|ch| (ch + 1) as u8);
        rows.push(DrumRow {
            id: new_id(),
            kind: DrumKind::from_name(name),
            color: None,
            name: name.to_string(),
            lane: None,
            slot: None,
            midi_note: Some(note),
            choke_group: None,
            input_note,
            midi_channel,
            strength: None,
            input_velocity: None,
            snap_divisor: None,
            muted: false,
            piece: None,
        });
    }
    let title = named(root, "string", "Name").and_then(|n| n.attribute("value")).unwrap_or("").trim();
    let m = DrumMap { id: new_id(), name: if title.is_empty() { fallback_name.trim().to_string() } else { title.to_string() }, rows, audio: Vec::new() };
    m.validate()?;
    Ok(m)
}

// ---------------------------------------------------------------- base64 (ADR 0047: our own code)

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding, as .NET writes a byte array.
pub fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            out.push(if i <= chunk.len() { BASE64[(n >> shift) as usize & 63] as char } else { '=' });
        }
    }
    out
}

/// Standard base64 with padding; `None` for anything else.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let t = text.as_bytes();
    if !t.len().is_multiple_of(4) {
        return None;
    }
    let value = |c: u8| BASE64.iter().position(|&b| b == c).map(|p| p as u32);
    let mut out = Vec::with_capacity(t.len() / 4 * 3);
    for (i, quad) in t.chunks(4).enumerate() {
        let last = i == t.len() / 4 - 1;
        let pad = quad.iter().rev().take_while(|&&c| c == b'=').count();
        if pad > 2 || (pad > 0 && !last) {
            return None;
        }
        let mut n = 0u32;
        for &c in &quad[..4 - pad] {
            n = (n << 6) | value(c)?;
        }
        n <<= 6 * pad as u32;
        let bytes = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        out.extend_from_slice(&bytes[..3 - pad]);
    }
    Some(out)
}
