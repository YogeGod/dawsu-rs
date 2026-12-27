//! The Drums view's rows. A kit piece with several sounds (rimshot, medium hit, ghost note) is one
//! lane that unfolds: folded, one row shows every sound's hits; unfolded, a row of its own stands
//! above a lane for each sound.

use super::{Action, Lanes, Row, header_layout, lane_rows, others_folded, overview_moments};
use crate::lanes::HeaderRow;
use dawsu_application::{
    Application,
    drum_view::{DrumRowSnapshot, ShownPiece, piece_fold_key, shown_pieces},
    view::SceneSnapshot,
};
use eframe::egui::{self, Pos2, Rect};

/// One sound of a kit piece as its hits show it.
#[derive(Clone, Debug, PartialEq)]
pub struct PieceSound {
    pub name: String,
    pub colour: Option<String>,
    /// A hit's size: a ghost note is smaller than a hard hit.
    pub size: f32,
}

/// The sounds a kit piece's row shows, and for each of its hits which one it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PieceHits {
    sounds: Vec<PieceSound>,
    of_hit: Vec<usize>,
}

impl PieceHits {
    pub fn sound(&self, hit: usize) -> Option<&PieceSound> {
        self.sounds.get(*self.of_hit.get(hit)?)
    }
}

impl Row {
    /// What a hit card calls hit `hit`: on a kit piece's row, its sound.
    pub fn hit_name(&self, hit: usize) -> &str {
        self.piece.as_ref().and_then(|p| p.sound(hit)).map_or(&self.name, |s| &s.name)
    }

    /// The lanes a color picked on this header goes to. A folded kit piece passes it to its main
    /// sound, which the others are shades of.
    pub fn own_colour_keys(&self) -> Vec<String> {
        if self.piece.is_some() { vec![self.colour_key.clone()] } else { self.member_colour_keys.clone() }
    }
}

/// The Drums view's rows, as the backend's drum view decided them (`SceneSnapshot::drum_rows`):
/// one row per drum with its lanes' hits on it, and a name-only row for a drum with no lane. The
/// view adds no lanes; turning it off shows the lanes again.
///
/// Through the lane options a drum shows when one of its lanes is used and
/// its name or one of its lanes' names matches the filter (Tauri `eligible(entry.row, entry.name, …)`).
/// A kit piece shows when one of its sounds does; its own name matches for all of them.
pub fn drum_lanes_with(scene: &SceneSnapshot, drums: &[DrumRowSnapshot], options: &crate::popovers::LaneOptions) -> Lanes {
    let all = lane_rows(scene, false);
    let (mut rows, mut header, mut pieces) = (Vec::new(), Vec::new(), Vec::new());
    let mut others = crate::lanes::OtherLanes { count: 0, folded: others_folded(scene) };
    let shows = |drum: &DrumRowSnapshot| {
        let members: Vec<usize> = if drum.rows.is_empty() { drum.row.into_iter().collect() } else { drum.rows.clone() };
        let lanes: Vec<_> = members.iter().filter_map(|&m| scene.lanes.get(m)).collect();
        let used = options.used.as_ref().is_none_or(|keys| lanes.iter().any(|l| keys.contains(&l.key)));
        let mut names: Vec<&str> = drum.name.iter().chain(&drum.piece).map(String::as_str).collect();
        names.extend(lanes.iter().map(|l| l.name.as_str()));
        used && crate::popovers::lane_matches(&names, &options.filter)
    };
    let shown = shown_pieces(drums);
    for (i, drum) in drums.iter().enumerate() {
        if let Some(piece) = shown.iter().find(|p| p.rows.contains(&i)) {
            if piece.rows[0] == i && piece.rows.iter().any(|&r| shows(&drums[r])) {
                let sounds = sound_rows(&all, drums, piece);
                let head = piece_row(piece, &sounds);
                if scene.lane_layout.as_ref().is_some_and(|l| l.family_collapsed(&piece_fold_key(&piece.name))) {
                    header.push(HeaderRow::Lane(rows.len()));
                    rows.push(head);
                } else {
                    header.push(HeaderRow::Piece(pieces.len()));
                    // No lane of the scene: nothing dropped or drawn here may reach the main sound.
                    pieces.push(Row { scene_row: usize::MAX, vst: None, ..head });
                    for (&r, sound) in piece.rows.iter().zip(sounds).filter(|(r, _)| shows(&drums[**r])) {
                        debug_assert!(drums[r].row.is_some());
                        header.push(HeaderRow::Lane(rows.len()));
                        rows.push(sound);
                    }
                }
            }
            continue;
        }
        if (options.kit_only && drum.drum_row_index.is_none()) || !shows(drum) {
            continue;
        }
        let Some(row) = drum_row(&all, drum) else {
            header.push(HeaderRow::Drum { name: drum.name.clone().unwrap_or_default(), index: drum.drum_row_index });
            continue;
        };
        // Lanes the drum map does not bind follow the drums, under the "Other lanes" divider.
        let other = drum.drum_row_index.is_none();
        if other && others.count == 0 {
            header.push(HeaderRow::Divider);
        }
        others.count += usize::from(other);
        if !(other && others.folded) {
            header.push(HeaderRow::Lane(rows.len()));
        }
        rows.push(row);
    }
    Lanes { rows, header, pieces, hidden_skin: 0, folder_colours: Default::default(), others, overview: overview_moments(scene) }
}

/// One drum's row with the hits of its lanes; `None` for a drum with no lane.
fn drum_row(all: &[Row], drum: &DrumRowSnapshot) -> Option<Row> {
    let primary = drum.row.filter(|&r| r < all.len())?;
    let members: Vec<usize> = if drum.rows.is_empty() { vec![primary] } else { drum.rows.iter().copied().filter(|&r| r < all.len()).collect() };
    let lane = &all[primary];
    // A drum row's own color, else its kind's standard color, never the osu! lane color. "Other
    // lanes" keep their osu! lane color, so Ctrl+Alt+wheel stays visible on them too.
    let colour = if drum.drum_row_index.is_some() { drum.color.clone().or_else(|| drum.standard_color.clone()) } else { lane.colour.clone() };
    let lanes: Vec<&Row> = members.iter().map(|&m| &all[m]).collect();
    // A drum's name says nothing about the osu! sound under it, so the name's tip does.
    let caption = drum.name.as_ref().map(|_| match &lane.caption {
        Some(sample) => format!("{} · {} · {sample}", lane.set, lane.name),
        None => format!("{} · {}", lane.set, lane.name),
    });
    Some(Row { name: drum.name.clone().unwrap_or_else(|| lane.name.clone()), colour, caption, ..joined(lane, &lanes).0 })
}

/// `lane` with the hits of `lanes` on it in time order, and which of `lanes` each hit came from.
fn joined(lane: &Row, lanes: &[&Row]) -> (Row, Vec<usize>) {
    let mut hits: Vec<(usize, usize)> = lanes.iter().enumerate().flat_map(|(l, row)| (0..row.hits_ms.len()).map(move |h| (l, h))).collect();
    hits.sort_by(|a, b| lanes[a.0].hits_ms[a.1].total_cmp(&lanes[b.0].hits_ms[b.1]));
    let row = Row {
        caption: None,
        set: String::new(),
        members: lanes.iter().flat_map(|l| l.members.clone()).collect(),
        keys: lanes.iter().flat_map(|l| l.keys.clone()).collect(),
        member_colour_keys: lanes.iter().flat_map(|l| l.member_colour_keys.clone()).collect(),
        muted: lanes.iter().all(|l| l.muted),
        solo: lanes.iter().any(|l| l.solo),
        // The drum view adds no lanes and removes none (vault rule), while still allowing sample replacement.
        family: None,
        family_head: false,
        layer: false,
        can_add_layer: false,
        remove: None,
        can_replace: !lanes.is_empty() && lanes.iter().all(|l| l.can_replace),
        hits_ms: hits.iter().map(|&(l, h)| lanes[l].hits_ms[h]).collect(),
        volumes: hits.iter().map(|&(l, h)| lanes[l].volumes[h]).collect(),
        selected: hits.iter().map(|&(l, h)| lanes[l].selected[h]).collect(),
        gains: hits.iter().map(|&(l, h)| lanes[l].gains[h]).collect(),
        on_object: hits.iter().map(|&(l, h)| lanes[l].on_object[h]).collect(),
        hit_colors: hits.iter().map(|&(l, h)| lanes[l].hit_colors.get(h).copied().flatten()).collect(),
        ..lane.clone()
    };
    (row, hits.into_iter().map(|h| h.0).collect())
}

/// The lanes under an unfolded piece, one per sound, in its shades.
fn sound_rows(all: &[Row], drums: &[DrumRowSnapshot], piece: &ShownPiece) -> Vec<Row> {
    let main = &drums[piece.rows[0]];
    let base = main.color.as_deref().or(main.standard_color.as_deref());
    let rows = piece.rows.iter().enumerate().filter_map(|(place, &r)| {
        let drum = &drums[r];
        let row = drum_row(all, drum)?;
        let colour = drum.color.clone().or_else(|| base.map(|base| shade(base, place, drum.strength)));
        let sound = PieceSound { name: row.name.clone(), colour: colour.clone(), size: hit_size(drum.strength) };
        let hits = PieceHits { sounds: vec![sound], of_hit: vec![0; row.hits_ms.len()] };
        let name = name_in_piece(&row.name, &piece.name).to_owned();
        Some(Row { name, colour, family: Some(piece_fold_key(&piece.name)), layer: true, piece: Some(hits), ..row })
    });
    rows.collect()
}

/// The piece's own row over the lanes of its `sounds`; the first is the main one.
fn piece_row(piece: &ShownPiece, sounds: &[Row]) -> Row {
    let lanes: Vec<&Row> = sounds.iter().collect();
    let (row, of_hit) = joined(lanes[0], &lanes);
    let of_piece = |row: &Row| row.piece.as_ref().and_then(|p| p.sounds.first().cloned());
    let hits = PieceHits { sounds: sounds.iter().filter_map(of_piece).collect(), of_hit };
    Row { name: piece.name.clone(), family: Some(piece_fold_key(&piece.name)), family_head: true, piece: Some(hits), can_replace: sounds[0].can_replace, ..row }
}

/// "Tight Tip" for "Hats Tight Tip" under Hats; a name that is only the piece's stays.
fn name_in_piece<'a>(name: &'a str, piece: &str) -> &'a str {
    let rest = name.get(..piece.len()).filter(|start| start.eq_ignore_ascii_case(piece)).and_then(|_| name[piece.len()..].strip_prefix(' '));
    rest.map(str::trim).filter(|rest| !rest.is_empty()).unwrap_or(name)
}

/// A hit's size at the velocity its sound plays with: about half for a ghost note, full for the
/// hardest hit and for a sound without a velocity of its own. Never larger, so rows keep their height.
fn hit_size(strength: Option<u8>) -> f32 {
    strength.map_or(1.0, |v| 0.4 + 0.6 * f32::from(v) / 127.0)
}

/// A sound's shade of the piece's color: darker when it is played softer than a medium hit, lighter
/// when harder. Sounds without a velocity take steps by their place; the main one is the color itself.
pub(crate) fn shade(base: &str, place: usize, strength: Option<u8>) -> String {
    const STEPS: [f32; 6] = [0.35, -0.3, 0.55, -0.45, 0.2, -0.15];
    let toward = match strength {
        Some(v) => ((f32::from(v) - 80.0) / 110.0).clamp(-0.5, 0.5),
        None if place == 0 => 0.0,
        None => STEPS[(place - 1) % STEPS.len()],
    };
    let end = if toward < 0.0 { "#000000" } else { "#ffffff" };
    // The mix keeps the hue of its first color.
    crate::colour::mix_into_canvas(base, f64::from(1.0 - toward.abs()) * 100.0, end)
}

/// The header of an unfolded kit piece: its arrow, name, and M and S for all of its sounds, where
/// the folded lane has them.
pub(super) fn paint_piece_header(ui: &mut egui::Ui, painter: &egui::Painter, app: &Application, head: Rect, row: &Row, actions: &mut Vec<Action>) {
    let p = crate::theme::palette();
    let shades = crate::colour::lane_shades(row.colour.as_deref());
    let band = Rect::from_min_max(head.min, Pos2::new(head.right(), head.bottom() - 1.0));
    painter.rect_filled(band, 0.0, crate::colour::colour32(&shades.header, 255));
    painter.rect_filled(Rect::from_min_size(band.min, egui::vec2(4.0, band.height())), 0.0, crate::colour::colour32(&shades.strip, 255));
    let (slots, mid) = (header_layout::header_slots(head.left(), head.right(), row), head.center().y);
    let side = header_layout::mute_solo_side(head.height()).min(if head.width() < 170.0 { 18.0 } else { 24.0 });
    for (x, label, verb, on, fill, mute) in [(slots.mute, "M", "Mute", row.muted, p.accent, true), (slots.solo, "S", "Solo", row.solo, p.warning, false)] {
        if header_layout::mute_solo(ui, Pos2::new(x, mid), side, label, on, fill, &format!("{verb} {}", row.name), &row.family) {
            actions.push(Action::RowMix { keys: row.keys.clone(), mute });
        }
    }
    let end = header_layout::EndControls { row, slots, mid, bulk: false, collapsed: false, reveal: false };
    header_layout::paint_end_controls(ui, painter, app, &end, actions);
    let name = Rect::from_min_max(Pos2::new(slots.name_left, head.top()), Pos2::new(slots.name_right, head.bottom()));
    ui.interact(name, ui.scope_id().with(("piece-name", &row.family)), egui::Sense::hover())
        .on_hover_text(format!("{}: all its sounds together. Draw on the lanes below.", row.name));
    if app.preferences().lane_names {
        header_layout::paint_name(ui, name, &row.name, if row.muted { p.muted } else { p.text }, head.width() < 170.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_drops_the_pieces_name_only_when_something_is_left() {
        for (name, want) in
            [("Hats Tight Tip", "Tight Tip"), ("HATS Open", "Open"), ("Hats", "Hats"), ("Hatstand", "Hatstand"), ("Hät", "Hät"), ("Ghost", "Ghost")]
        {
            assert_eq!(name_in_piece(name, "Hats"), want);
        }
    }

    #[test]
    fn softer_sounds_are_smaller_and_darker() {
        let light = |hex: &str| dawsu_hitsounding::colors::parse_hex_rgb(hex).unwrap().iter().map(|&c| u32::from(c)).sum::<u32>();
        let shades: Vec<u32> = [30, 80, 118].map(|v| light(&shade("#e2574c", 1, Some(v)))).to_vec();
        assert!(shades[0] < shades[1] && shades[1] < shades[2], "{shades:?}");
        assert!(hit_size(Some(30)) < hit_size(Some(80)) && hit_size(Some(127)) <= 1.0 && hit_size(None) == 1.0);
        assert_eq!(light(&shade("#e2574c", 0, None)), light("#e2574c"));
    }
}
