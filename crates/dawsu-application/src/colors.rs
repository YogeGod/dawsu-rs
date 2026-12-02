//! Application-layer track (lane) and event (hit) color commands, exact-cased
//! `LaneLayout` projection, deterministic session persistence, and undo/redo sync.

use crate::project::{self, LaneLayout, ProjectHitColor, SessionSettings};
use crate::{Application, Document};
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::colors::{normalize_hex_color, parse_hex_rgb};
use dawsu_hitsounding::{Hitsounds, MomentId};
use std::collections::{BTreeMap, HashSet};

/// Snapshot of `(lane_colors, hit_colors)` before a history jump so we persist
/// to `SessionSettings` only when undo/redo/go_to_history actually changed colors.
pub(crate) struct ColorHistorySnapshot {
    lane_colors: BTreeMap<SampleIdentity, String>,
    hit_colors: Option<Vec<ProjectHitColor>>,
}

/// Projects `Hitsounds.lane_colors` into `LaneLayout.lane_colours` keyed by each live lane's
/// **exact-cased** `lane_layout_key(slot)` (falling back to the canonical `visibility_key` for
/// lanes not currently present in the document) so uppercase custom sample files always resolve.
pub(crate) fn projected_lane_colours(doc: &Document) -> BTreeMap<String, String> {
    let hits = doc.composer.hitsounds();
    let mut out = BTreeMap::new();
    let mut covered_canonical: HashSet<String> = HashSet::new();

    for lane in &doc.composer.lanes {
        let slot = hits.lane_slot(lane).unwrap_or(lane);
        if let Some(hex) = hits.lane_color(slot) {
            let exact_key = crate::lane_layout_key(slot);
            covered_canonical.insert(canonical_layout_key(slot));
            out.insert(exact_key, hex.to_owned());
        }
    }
    for (vis_key, hex) in hits.lane_colors() {
        let canon = canonical_layout_key(vis_key);
        if !covered_canonical.contains(&canon) {
            out.insert(crate::lane_layout_key(vis_key), hex.to_owned());
        }
    }
    out
}

fn canonical_layout_key(id: &SampleIdentity) -> String {
    match id {
        SampleIdentity::File(name) => format!("File|{}", name.replace('\\', "/").to_ascii_lowercase()),
        _ => crate::lane_layout_key(id),
    }
}

/// Syncs `doc.lane_layout.lane_colours` from `Hitsounds.lane_colors`. Returns `true` if changed.
pub(crate) fn sync_document_lane_colours(doc: &mut Document) -> bool {
    let projected = projected_lane_colours(doc);
    let current = doc
        .lane_layout
        .as_ref()
        .map(|l| &l.lane_colours);
    if current == Some(&projected) || (current.is_none() && projected.is_empty()) {
        return false;
    }
    let mut layout = doc.lane_layout.clone().unwrap_or_default();
    layout.lane_colours = projected;
    layout.normalise();
    doc.lane_layout = Some(layout);
    true
}

/// Collects a deterministic, sorted list of per-hit color overrides for `SessionSettings`.
pub(crate) fn collect_project_hit_colors(hits: &Hitsounds) -> Option<Vec<ProjectHitColor>> {
    let mut entries = Vec::new();
    for (idx, moment) in hits.moments().iter().enumerate() {
        let time = moment.time().ms();
        for (lane, hex) in moment.hit_colors() {
            entries.push(ProjectHitColor {
                time,
                lane: project::lane_key(lane),
                color: hex.to_owned(),
                moment_ordinal: Some(idx),
            });
        }
    }
    if entries.is_empty() {
        return None;
    }
    entries.sort_by(|a, b| {
        a.time
            .to_bits()
            .cmp(&b.time.to_bits())
            .then_with(|| a.moment_ordinal.cmp(&b.moment_ordinal))
            .then_with(|| a.lane.cmp(&b.lane))
    });
    Some(entries)
}

/// Restores `lane_colors` and `hit_colors` from persisted `SessionSettings` into `Hitsounds`
/// without creating undo history entries or marking the `.osu` dirty.
pub(crate) fn restore_colors_on_open(doc: &mut Document, session: Option<&SessionSettings>) {
    let Some(settings) = session else {
        return;
    };
    if let Some(layout) = settings.lane_layout.as_ref()
        && !layout.lane_colours.is_empty()
    {
        let restored: Vec<(SampleIdentity, String)> = layout
            .lane_colours
            .iter()
            .filter_map(|(k, hex)| {
                let id = project::lane_identity(k)?;
                let norm = normalize_hex_color(hex)?;
                Some((id, norm))
            })
            .collect();
        if !restored.is_empty() {
            doc.composer.history.update_external(|hits| {
                hits.restore_lane_colors(restored.iter().cloned());
            });
        }
    }

    if let Some(saved_hits) = settings.hit_colors.as_deref()
        && !saved_hits.is_empty()
    {
        doc.composer.history.update_external(|hits| {
            for entry in saved_hits {
                if !entry.time.is_finite() {
                    continue;
                }
                let Some(hex) = normalize_hex_color(&entry.color) else {
                    continue;
                };
                let Some(lane) = project::lane_identity(&entry.lane) else {
                    continue;
                };
                let target_idx = entry
                    .moment_ordinal
                    .filter(|&idx| {
                        hits.moments().get(idx).is_some_and(|m| {
                            m.time().ms().to_bits() == entry.time.to_bits()
                                && m.has_hit(&lane)
                                && m.hit_color(&lane).is_none()
                        })
                    })
                    .or_else(|| {
                        hits.moments()
                            .iter()
                            .enumerate()
                            .filter(|(_, m)| {
                                (m.time().ms() - entry.time).abs() <= 1.0
                                    && m.has_hit(&lane)
                                    && m.hit_color(&lane).is_none()
                            })
                            .min_by(|(_, a), (_, b)| {
                                (a.time().ms() - entry.time)
                                    .abs()
                                    .total_cmp(&(b.time().ms() - entry.time).abs())
                            })
                            .map(|(idx, _)| idx)
                    });
                if let Some(idx) = target_idx {
                    hits.set_hit_color(MomentId(idx), &lane, Some(&hex));
                }
            }
        });
    }

    sync_document_lane_colours(doc);
}

impl Application {
    pub(crate) fn snapshot_colors_for_history(&self) -> Option<ColorHistorySnapshot> {
        let hits = self.document.as_ref()?.composer.hitsounds();
        Some(ColorHistorySnapshot {
            lane_colors: hits
                .lane_colors()
                .map(|(k, v)| (k.clone(), v.to_owned()))
                .collect(),
            hit_colors: collect_project_hit_colors(hits),
        })
    }

    pub(crate) fn sync_colors_after_history_step(&mut self, before: Option<ColorHistorySnapshot>) {
        let Some(before) = before else {
            return;
        };
        let changed = {
            let Some(doc) = self.document.as_mut() else {
                return;
            };
            let hits = doc.composer.hitsounds();
            let now_lane: BTreeMap<SampleIdentity, String> = hits
                .lane_colors()
                .map(|(k, v)| (k.clone(), v.to_owned()))
                .collect();
            let now_hit = collect_project_hit_colors(hits);
            let diff = now_lane != before.lane_colors || now_hit != before.hit_colors;
            if diff {
                sync_document_lane_colours(doc);
            }
            diff
        };
        if changed {
            let _ = self.write_session(None, None, None, None);
            self.bump_view_revision();
        }
    }

    /// Sets or clears custom track colors for one or more lanes (by `SceneLane::colour_key` /
    /// `project::lane_key`) as one undoable view step (`affects_save = false`) and persists to
    /// `SessionSettings` immediately via `safe_write`.
    pub fn set_lanes_color(
        &mut self,
        colour_keys: &[String],
        color: Option<&str>,
    ) -> Result<bool, String> {
        if self.busy || self.is_stroke_open() {
            return Err("Finish the current edit before changing track colors.".into());
        }
        let normalized = match color {
            Some(raw) => Some(
                normalize_hex_color(raw)
                    .ok_or_else(|| format!("Invalid hex color {raw:?}; expected #rrggbb."))?,
            ),
            None => None,
        };
        let identities: Vec<SampleIdentity> = colour_keys
            .iter()
            .filter_map(|k| project::lane_identity(k))
            .collect();
        if identities.is_empty() {
            return Ok(false);
        }
        let changed = {
            let doc = self.document.as_mut().ok_or("Open a difficulty first.")?;
            let changed = doc
                .composer
                .set_lanes_color(&identities, normalized.as_deref());
            if changed {
                sync_document_lane_colours(doc);
            }
            changed
        };
        if changed {
            self.write_session(None, None, None, None)?;
            self.bump_view_revision();
        }
        Ok(changed)
    }

    /// Sets or clears an explicit color override on all currently selected Hitsounds/Drums events
    /// as one undoable view step (`affects_save = false`) and persists to `SessionSettings`.
    pub fn set_selected_event_color(&mut self, color: Option<&str>) -> Result<bool, String> {
        if self.busy || self.is_stroke_open() {
            return Err("Finish the current edit before changing event colors.".into());
        }
        let normalized = match color {
            Some(raw) => Some(
                normalize_hex_color(raw)
                    .ok_or_else(|| format!("Invalid hex color {raw:?}; expected #rrggbb."))?,
            ),
            None => None,
        };
        let changed = {
            let doc = self.document.as_mut().ok_or("Open a difficulty first.")?;
            doc.composer.set_selected_hit_colors(normalized.as_deref())
        };
        if changed {
            self.write_session(None, None, None, None)?;
            self.bump_view_revision();
        }
        Ok(changed)
    }

    /// Summarizes the explicit event-color override of the current Hitsounds/Drums selection:
    /// `None` when nothing is selected, `Some(Some(rgb))` when all selected hits share the same
    /// explicit override, or `Some(None)` when default/mixed.
    pub fn selected_event_color(&self) -> Option<Option<[u8; 3]>> {
        let doc = self.document.as_ref()?;
        let items = doc.composer.selected.items();
        if items.is_empty() {
            return None;
        }
        let moments = doc.composer.hitsounds().moments();
        let mut iter = items.iter().filter_map(|k| {
            let m = moments.get(k.moment)?;
            m.has_hit(&k.lane)
                .then(|| m.hit_color(&k.lane).and_then(parse_hex_rgb))
        });
        let first = iter.next()?;
        if iter.all(|c| c == first) {
            Some(first)
        } else {
            Some(None)
        }
    }

    /// Legacy compatibility bridge: when a caller updates `LaneLayout::lane_colours` directly via
    /// `set_lane_layout`, mirror those colors into `Hitsounds.lane_colors` via `update_external`.
    pub(crate) fn sync_hitsounds_from_lane_layout(doc: &mut Document, layout: &LaneLayout) {
        let pairs: Vec<(SampleIdentity, String)> = layout
            .lane_colours
            .iter()
            .filter_map(|(k, hex)| {
                let id = project::lane_identity(k)?;
                let norm = normalize_hex_color(hex)?;
                Some((id, norm))
            })
            .collect();
        doc.composer.history.update_external(|hits| {
            hits.restore_lane_colors(pairs.iter().cloned());
        });
    }
}
