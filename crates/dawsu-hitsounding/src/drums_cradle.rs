//! Live Cradle/GGD VST3 component state snapshot parser (`--** Cradle snapshot ... **--`).
//!
//! Many GGD/Cradle VST3 plug-ins return 0 entries from `IUnitInfo::getProgramPitchName`
//! (`NOTENAMES`), while their component state chunk carries a plain-text Lua snapshot
//! embedded in binary wrapper bytes (NUL-terminated) containing both `audio.samplers.sampler`
//! (kit-piece order and active articulations) and `midiMapping` (primary MIDI note numbers).

use std::collections::{HashMap, HashSet};

const CRADLE_MARKER: &[u8] = b"--** Cradle snapshot";
const MAX_CRADLE_BYTES: usize = 16 * 1024 * 1024;
const MAX_LUA_DEPTH: usize = 64;

/// Classification flags for one articulation candidate when rebuilding a drum map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArticulationFlags {
    pub is_choke: bool,
    pub is_misc_snare: bool,
    pub is_flex: bool,
}

impl ArticulationFlags {
    pub fn default_included(self) -> bool {
        !self.is_choke && !self.is_misc_snare && !self.is_flex
    }
}

/// One parsed articulation inside a Cradle/GGD kit piece.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CradleArticulation {
    pub display_name: String,
    pub raw_key: String,
    pub midi_note: u8,
    pub is_choke: bool,
    pub is_misc_snare: bool,
    pub is_flex: bool,
    pub default_included: bool,
}

/// One kit-piece group in kit order (e.g. `"Kicks"`, `"Snare"`, `"Hats"`, `"Ride"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CradleKitGroup {
    pub name: String,
    pub items: Vec<CradleArticulation>,
}

/// Parsed Cradle/GGD VST3 state snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CradleKit {
    pub plugin_name: Option<String>,
    pub company_name: Option<String>,
    pub bundle_identifier: Option<String>,
    pub groups: Vec<CradleKitGroup>,
}

/// Classifies an articulation name/group as choke, misc. snare, or flex.
pub fn classify_articulation(group: &str, name: &str) -> ArticulationFlags {
    let group_lower = group.to_ascii_lowercase();
    let name_lower = name.to_ascii_lowercase();
    let combined = format!("{group_lower} {name_lower}");
    let has_word = |haystack: &str, word: &str| haystack.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w == word);

    let is_choke = name_lower.contains("choke");
    let is_flex = has_word(&name_lower, "flex");
    let is_snare_piece = group_lower.contains("snare") || name_lower.contains("snare");
    let is_misc_snare =
        ["cross stick", "cross-stick", "crossstick", "sidestick", "side stick", "side-stick", "wires off", "wires-off"].iter().any(|kw| combined.contains(kw))
            || has_word(&name_lower, "flam")
            || has_word(&name_lower, "ruff")
            || has_word(&name_lower, "buzz")
            || (is_snare_piece && is_flex);

    ArticulationFlags { is_choke, is_misc_snare, is_flex }
}

/// Parses a Cradle Lua snapshot from a base64-encoded VST3 state chunk (or raw Lua text).
pub fn parse_cradle_state_b64(state_b64: &str) -> Option<CradleKit> {
    let trimmed = state_b64.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_CRADLE_BYTES * 2 {
        return None;
    }
    if trimmed.contains("--** Cradle snapshot") {
        return parse_cradle_lua_text(trimmed);
    }
    let clean: String = if trimmed.bytes().any(|b| b.is_ascii_whitespace()) {
        trimmed.bytes().filter(|b| !b.is_ascii_whitespace()).map(char::from).collect()
    } else {
        trimmed.to_string()
    };
    let bytes = crate::drums_io::base64_decode(&clean)?;
    parse_cradle_state_bytes(&bytes)
}

/// Parses a Cradle Lua snapshot from raw VST3 state bytes (binary header + NUL-terminated Lua).
pub fn parse_cradle_state_bytes(bytes: &[u8]) -> Option<CradleKit> {
    if bytes.is_empty() || bytes.len() > MAX_CRADLE_BYTES {
        return None;
    }
    let start = bytes.windows(CRADLE_MARKER.len()).position(|w| w == CRADLE_MARKER)?;
    let tail = &bytes[start..];
    let end = tail.iter().position(|&b| b == 0).unwrap_or(tail.len());
    let text = String::from_utf8_lossy(&tail[..end]);
    parse_cradle_lua_text(&text)
}

/// Parses a Cradle Lua snapshot from plain Lua snapshot text.
pub fn parse_cradle_lua_text(text: &str) -> Option<CradleKit> {
    if text.is_empty() || text.len() > MAX_CRADLE_BYTES {
        return None;
    }
    let mut parser = LuaParser::new(text);
    let mut project = ProjectInfo::default();
    let mut samplers: Vec<RawSampler> = Vec::new();
    let mut midi_mapping: HashMap<String, u8> = HashMap::new();

    loop {
        parser.skip_ws_and_comments();
        if parser.peek_char() == Some(',') {
            parser.advance_char();
            parser.skip_ws_and_comments();
        }
        if parser.is_eof() {
            break;
        }
        if parser.peek_char() == Some('{') {
            if !parser.parse_top_table(&mut project, &mut samplers, &mut midi_mapping, 0) {
                break;
            }
        } else if !parser.skip_value(0) {
            break;
        }
    }

    let groups = build_groups(samplers, &midi_mapping);
    if groups.is_empty() {
        return None;
    }
    Some(CradleKit { plugin_name: project.name, company_name: project.company_name, bundle_identifier: project.bundle_identifier, groups })
}

#[derive(Default)]
struct ProjectInfo {
    name: Option<String>,
    company_name: Option<String>,
    bundle_identifier: Option<String>,
}

struct RawSampler {
    name: String,
    articulation_keys: Vec<String>,
}

fn build_groups(samplers: Vec<RawSampler>, midi_mapping: &HashMap<String, u8>) -> Vec<CradleKitGroup> {
    let mut groups: Vec<CradleKitGroup> = Vec::new();

    if !samplers.is_empty() {
        for sampler in samplers {
            let sampler_name = sampler.name.trim();
            if sampler_name.is_empty() {
                continue;
            }
            let mut seen_keys = HashSet::new();
            let mut mapped: Vec<(String, u8, ArticulationFlags)> = Vec::new();
            for key in sampler.articulation_keys {
                if !seen_keys.insert(key.clone()) {
                    continue;
                }
                if let Some(&note) = midi_mapping.get(&key) {
                    let flags = classify_articulation(sampler_name, &key);
                    mapped.push((key, note, flags));
                }
            }
            if mapped.is_empty() {
                continue;
            }
            let main_count = mapped.iter().filter(|(_, _, f)| f.default_included()).count();
            let mut items: Vec<CradleArticulation> = mapped
                .into_iter()
                .map(|(raw_key, midi_note, flags)| {
                    let display_name = derive_display_name(sampler_name, &raw_key, main_count == 1 && flags.default_included());
                    CradleArticulation {
                        display_name,
                        raw_key,
                        midi_note,
                        is_choke: flags.is_choke,
                        is_misc_snare: flags.is_misc_snare,
                        is_flex: flags.is_flex,
                        default_included: flags.default_included(),
                    }
                })
                .collect();
            items.sort_by(|a, b| a.midi_note.cmp(&b.midi_note).then_with(|| a.display_name.cmp(&b.display_name)));
            groups.push(CradleKitGroup { name: sampler_name.to_string(), items });
        }
    } else if !midi_mapping.is_empty() {
        // Fallback if a Cradle variant carries `midiMapping` without `audio.samplers.sampler`.
        let mut entries: Vec<(&String, u8)> = midi_mapping.iter().map(|(k, &v)| (k, v)).collect();
        entries.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(b.0)));
        let mut group_idx: HashMap<String, usize> = HashMap::new();
        for (raw_key, midi_note) in entries {
            let piece = raw_key.split(" - ").next().unwrap_or(raw_key).trim();
            let flags = classify_articulation(piece, raw_key);
            let display_name = derive_display_name(piece, raw_key, false);
            let art = CradleArticulation {
                display_name,
                raw_key: raw_key.clone(),
                midi_note,
                is_choke: flags.is_choke,
                is_misc_snare: flags.is_misc_snare,
                is_flex: flags.is_flex,
                default_included: flags.default_included(),
            };
            if let Some(&idx) = group_idx.get(piece) {
                groups[idx].items.push(art);
            } else {
                group_idx.insert(piece.to_string(), groups.len());
                groups.push(CradleKitGroup { name: piece.to_string(), items: vec![art] });
            }
        }
    }

    merge_kick_groups(groups)
}

fn is_kick_group_name(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    lower == "kick" || lower.starts_with("kick ")
}

fn kick_order_rank(item: &CradleArticulation) -> u8 {
    let lower = item.display_name.trim().to_ascii_lowercase();
    let raw_lower = item.raw_key.to_ascii_lowercase();
    if lower.ends_with(" r") || lower.contains("right") || raw_lower.contains("right") {
        0
    } else if lower.ends_with(" l") || lower.contains("left") || raw_lower.contains("left") {
        1
    } else {
        2
    }
}

fn merge_kick_groups(groups: Vec<CradleKitGroup>) -> Vec<CradleKitGroup> {
    let kick_count = groups.iter().filter(|g| is_kick_group_name(&g.name)).count();
    if kick_count < 2 {
        return groups;
    }
    let mut merged: Vec<CradleKitGroup> = Vec::with_capacity(groups.len() - kick_count + 1);
    let mut kicks_slot: Option<usize> = None;
    for group in groups {
        if is_kick_group_name(&group.name) {
            if let Some(slot) = kicks_slot {
                merged[slot].items.extend(group.items);
            } else {
                kicks_slot = Some(merged.len());
                merged.push(CradleKitGroup { name: "Kicks".to_string(), items: group.items });
            }
        } else {
            merged.push(group);
        }
    }
    if let Some(slot) = kicks_slot {
        merged[slot].items.sort_by(|a, b| {
            kick_order_rank(a).cmp(&kick_order_rank(b)).then_with(|| a.midi_note.cmp(&b.midi_note)).then_with(|| a.display_name.cmp(&b.display_name))
        });
    }
    merged
}

fn derive_display_name(sampler_name: &str, raw_key: &str, single_main_hit: bool) -> String {
    let piece = sampler_name.trim();
    if single_main_hit {
        return piece.to_string();
    }
    let suffix = raw_key
        .split_once(" - ")
        .map(|(_, tail)| tail.replace(" - ", " "))
        .or_else(|| raw_key.split_once(": ").map(|(_, tail)| tail.to_string()))
        .unwrap_or_else(|| raw_key.to_string());
    let suffix = suffix.trim();
    if suffix.is_empty() || suffix.eq_ignore_ascii_case("hit") {
        return piece.to_string();
    }
    let suffix_lower = suffix.to_ascii_lowercase();
    let piece_lower = piece.to_ascii_lowercase();
    if suffix_lower == piece_lower || suffix_lower.strip_prefix(&piece_lower).is_some_and(|rest| rest.starts_with(' ') || rest.starts_with('-')) {
        return suffix.to_string();
    }
    format!("{piece} {suffix}")
}

// ---------------------------------------------------------------- Selective Lua table parser

struct LuaParser<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> LuaParser<'a> {
    fn new(src: &'a str) -> Self {
        Self { src, pos: 0 }
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn is_eof(&self) -> bool {
        self.pos >= self.src.len()
    }

    fn peek_char(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn advance_char(&mut self) -> Option<char> {
        let ch = self.peek_char()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn starts_with(&self, s: &str) -> bool {
        self.rest().starts_with(s)
    }

    fn skip_ws_and_comments(&mut self) {
        loop {
            while let Some(ch) = self.peek_char() {
                if ch.is_whitespace() {
                    self.advance_char();
                } else {
                    break;
                }
            }
            if self.starts_with("--") {
                self.pos += 2;
                if self.starts_with("[[") {
                    self.pos += 2;
                    if let Some(end) = self.rest().find("]]") {
                        self.pos += end + 2;
                    } else {
                        self.pos = self.src.len();
                    }
                } else if let Some(nl) = self.rest().find('\n') {
                    self.pos += nl + 1;
                } else {
                    self.pos = self.src.len();
                }
            } else {
                break;
            }
        }
    }

    fn consume_char(&mut self, expected: char) -> bool {
        self.skip_ws_and_comments();
        if self.peek_char() == Some(expected) {
            self.advance_char();
            true
        } else {
            false
        }
    }

    fn parse_string(&mut self) -> Option<String> {
        self.skip_ws_and_comments();
        let quote = self.peek_char()?;
        if quote != '"' && quote != '\'' {
            return None;
        }
        self.advance_char();
        let mut out = String::new();
        while let Some(ch) = self.advance_char() {
            if ch == quote {
                return Some(out);
            }
            if ch == '\\' {
                let esc = self.advance_char()?;
                match esc {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    '\\' => out.push('\\'),
                    '"' => out.push('"'),
                    '\'' => out.push('\''),
                    other => out.push(other),
                }
            } else {
                out.push(ch);
            }
        }
        None
    }

    fn parse_ident(&mut self) -> Option<&'a str> {
        self.skip_ws_and_comments();
        let start = self.pos;
        let first = self.peek_char()?;
        if !(first.is_ascii_alphabetic() || first == '_') {
            return None;
        }
        self.advance_char();
        while let Some(ch) = self.peek_char() {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                self.advance_char();
            } else {
                break;
            }
        }
        Some(&self.src[start..self.pos])
    }

    fn parse_number_str(&mut self) -> Option<&'a str> {
        self.skip_ws_and_comments();
        let start = self.pos;
        if self.peek_char() == Some('-') {
            self.advance_char();
        }
        let mut has_digit = false;
        while let Some(ch) = self.peek_char() {
            if ch.is_ascii_digit() {
                has_digit = true;
                self.advance_char();
            } else {
                break;
            }
        }
        if self.peek_char() == Some('.') {
            self.advance_char();
            while let Some(ch) = self.peek_char() {
                if ch.is_ascii_digit() {
                    has_digit = true;
                    self.advance_char();
                } else {
                    break;
                }
            }
        }
        if !has_digit {
            self.pos = start;
            return None;
        }
        if matches!(self.peek_char(), Some('e' | 'E')) {
            self.advance_char();
            if matches!(self.peek_char(), Some('+' | '-')) {
                self.advance_char();
            }
            while let Some(ch) = self.peek_char() {
                if ch.is_ascii_digit() {
                    self.advance_char();
                } else {
                    break;
                }
            }
        }
        Some(&self.src[start..self.pos])
    }

    /// Parses one table entry key when present (`ident =` or `["str"] =` or `[num] =`).
    /// Returns `Ok(Some(key))` for a string/identifier key, `Ok(None)` for a numeric bracket key,
    /// or `Err(())` when the entry is positional (no `=`).
    fn try_parse_table_key(&mut self) -> Result<Option<String>, ()> {
        self.skip_ws_and_comments();
        let saved = self.pos;
        match self.peek_char() {
            Some('[') => {
                self.advance_char();
                self.skip_ws_and_comments();
                let key = if matches!(self.peek_char(), Some('"' | '\'')) {
                    self.parse_string()
                } else {
                    let _ = self.parse_number_str();
                    None
                };
                if self.consume_char(']') && self.consume_char('=') {
                    Ok(key)
                } else {
                    self.pos = saved;
                    Err(())
                }
            }
            Some(ch) if ch.is_ascii_alphabetic() || ch == '_' => {
                let ident = self.parse_ident().map(str::to_string);
                if self.consume_char('=') {
                    Ok(ident)
                } else {
                    self.pos = saved;
                    Err(())
                }
            }
            _ => Err(()),
        }
    }

    fn consume_entry_sep(&mut self) {
        self.skip_ws_and_comments();
        if matches!(self.peek_char(), Some(',' | ';')) {
            self.advance_char();
        }
    }

    fn skip_value(&mut self, depth: usize) -> bool {
        if depth > MAX_LUA_DEPTH {
            return false;
        }
        self.skip_ws_and_comments();
        match self.peek_char() {
            Some('{') => self.skip_table(depth + 1),
            Some('"' | '\'') => self.parse_string().is_some(),
            Some('-' | '0'..='9' | '.') => self.parse_number_str().is_some(),
            Some(ch) if ch.is_ascii_alphabetic() || ch == '_' => self.parse_ident().is_some(),
            _ => false,
        }
    }

    fn skip_table(&mut self, depth: usize) -> bool {
        self.parse_table(depth, |p, _| p.skip_value(depth + 1))
    }

    fn parse_table(&mut self, depth: usize, mut on_entry: impl FnMut(&mut Self, Option<String>) -> bool) -> bool {
        if depth > MAX_LUA_DEPTH || !self.consume_char('{') {
            return false;
        }
        loop {
            self.skip_ws_and_comments();
            if self.consume_char('}') {
                return true;
            }
            if self.is_eof() {
                return false;
            }
            let key = self.try_parse_table_key().ok().flatten();
            if !on_entry(self, key) {
                return false;
            }
            self.consume_entry_sep();
        }
    }

    fn parse_top_table(&mut self, project: &mut ProjectInfo, samplers: &mut Vec<RawSampler>, midi_mapping: &mut HashMap<String, u8>, depth: usize) -> bool {
        self.parse_table(depth, |p, key| match key.as_deref() {
            Some("name") => p.parse_string().map_or_else(
                || p.skip_value(depth + 1),
                |s| {
                    project.name.get_or_insert(s);
                    true
                },
            ),
            Some("companyName") => p.parse_string().map_or_else(
                || p.skip_value(depth + 1),
                |s| {
                    project.company_name = Some(s);
                    true
                },
            ),
            Some("bundleIdentifier") => p.parse_string().map_or_else(
                || p.skip_value(depth + 1),
                |s| {
                    project.bundle_identifier = Some(s);
                    true
                },
            ),
            Some("audio") => p.parse_audio_table(samplers, depth + 1),
            Some("midiMapping") => p.parse_midi_mapping_table(midi_mapping, depth + 1),
            _ => p.skip_value(depth + 1),
        })
    }

    fn parse_audio_table(&mut self, samplers: &mut Vec<RawSampler>, depth: usize) -> bool {
        self.parse_table(depth, |p, key| match key.as_deref() {
            Some("samplers") => p.parse_table(depth + 1, |p2, k| match k.as_deref() {
                Some("sampler") => p2.parse_sampler_array(samplers, depth + 2),
                _ => p2.skip_value(depth + 2),
            }),
            Some("sampler") => p.parse_sampler_array(samplers, depth + 1),
            _ => p.skip_value(depth + 1),
        })
    }

    fn parse_sampler_array(&mut self, samplers: &mut Vec<RawSampler>, depth: usize) -> bool {
        self.parse_table(depth, |p, _| {
            p.skip_ws_and_comments();
            if p.peek_char() == Some('{') {
                if let Some(entry) = p.parse_sampler_entry(depth + 1) {
                    samplers.push(entry);
                    true
                } else {
                    false
                }
            } else {
                p.skip_value(depth + 1)
            }
        })
    }

    fn parse_sampler_entry(&mut self, depth: usize) -> Option<RawSampler> {
        let mut name = String::new();
        let mut articulation_keys = Vec::new();
        let ok = self.parse_table(depth, |p, key| match key.as_deref() {
            Some("samplerName") => p.parse_string().map_or_else(
                || p.skip_value(depth + 1),
                |s| {
                    name = s;
                    true
                },
            ),
            Some("articulationGains") => p.parse_table(depth + 1, |p2, art_key| {
                if let Some(k) = art_key {
                    articulation_keys.push(k);
                }
                p2.skip_value(depth + 2)
            }),
            _ => p.skip_value(depth + 1),
        });
        ok.then_some(RawSampler { name, articulation_keys })
    }

    fn parse_midi_mapping_table(&mut self, mapping: &mut HashMap<String, u8>, depth: usize) -> bool {
        self.parse_table(depth, |p, key| {
            let Some(key) = key else {
                return p.skip_value(depth + 1);
            };
            p.skip_ws_and_comments();
            if p.peek_char() == Some('{') {
                match p.parse_primary_midi_note_array(depth + 1) {
                    Some(Some(note)) => {
                        mapping.insert(key, note);
                        true
                    }
                    Some(None) => true,
                    None => false,
                }
            } else {
                p.skip_value(depth + 1)
            }
        })
    }

    /// Parses a MIDI mapping entry `{ 36, -1 }` and returns `Some(Some(primary_note))` for the
    /// first valid `0..=127` positional integer, `Some(None)` if unmapped or a named sub-table
    /// like `CC = { ccMax = 1, ... }`, or `None` on syntax error.
    fn parse_primary_midi_note_array(&mut self, depth: usize) -> Option<Option<u8>> {
        let mut primary: Option<u8> = None;
        let ok = self.parse_table(depth, |p, key| {
            if key.is_some() {
                p.skip_value(depth + 1)
            } else if let Some(num) = p.parse_number_str() {
                if primary.is_none()
                    && let Ok(val) = num.parse::<i32>()
                    && (0..=127).contains(&val)
                {
                    primary = Some(val as u8);
                }
                true
            } else {
                p.skip_value(depth + 1)
            }
        });
        ok.then_some(primary)
    }
}
