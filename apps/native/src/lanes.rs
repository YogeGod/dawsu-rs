//! Lane headers: how a lane is named and which sample-set folder it sits in.

use dawsu_application::view::{SceneLane, SceneSnapshot};

/// A lane's sound icon (Tauri `lib/lanes.js` `laneIcons`): one of the seven 16 px line glyphs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LaneIcon {
    Normal,
    Whistle,
    Finish,
    Clap,
    Slide,
    Tick,
    #[default]
    File,
}

/// A lane's name in its header and its tag: "Clap 2" in "Soft", "Normal" in "Soft · skin", a map
/// file under "File", one of dawsu!'s mixes under "Mix".
#[derive(Clone, Debug, PartialEq)]
pub struct LaneSound {
    pub name: String,
    pub set: String,
    pub icon: LaneIcon,
}

/// `laneSound`: `group` is the lane's sample set word, `index` its custom index (0 is the skin's
/// sample), `family` the index-0 name of its sound (`soft-hitclap`). File lanes have none of them.
pub fn lane_sound(name: &str, group: Option<&str>, index: Option<u32>, family: Option<&str>) -> LaneSound {
    let Some(group) = group else {
        return match mix_sample_name(name) {
            Some(mix) => LaneSound { name: mix, set: "Mix".into(), icon: LaneIcon::File },
            None => LaneSound { name: name.into(), set: "File".into(), icon: LaneIcon::File },
        };
    };
    let set = capitalise(group) + if index == Some(0) { " · skin" } else { "" };
    let sound = family.map(|f| f.split_once('-').map_or(f, |(_, sound)| sound)).and_then(sound_info);
    match sound {
        Some((sound, icon)) => LaneSound { name: sound.to_string() + &index.filter(|&i| i > 1).map(|i| format!(" {i}")).unwrap_or_default(), set, icon },
        None => LaneSound { name: name.into(), set, icon: LaneIcon::File },
    }
}

/// `laneSounds`: the sound part of a lane name and its icon, as a header reads it.
fn sound_info(sound: &str) -> Option<(&'static str, LaneIcon)> {
    Some(match sound {
        "hitnormal" => ("Normal", LaneIcon::Normal),
        "hitwhistle" => ("Whistle", LaneIcon::Whistle),
        "hitfinish" => ("Finish", LaneIcon::Finish),
        "hitclap" => ("Clap", LaneIcon::Clap),
        "sliderslide" => ("Slide", LaneIcon::Slide),
        "sliderwhistle" => ("Slide whistle", LaneIcon::Whistle),
        "slidertick" => ("Tick", LaneIcon::Tick),
        _ => return None,
    })
}

/// An addition (whistle, finish, clap) plays on top of the hit's normal sound; the header's icon
/// tile gets a "+" badge so it reads apart from the hitnormal lanes at a glance (owner, 2026-12-12).
pub fn is_addition(icon: LaneIcon) -> bool {
    matches!(icon, LaneIcon::Whistle | LaneIcon::Finish | LaneIcon::Clap)
}

/// Hover text of a lane's icon tile: what a normal and an addition sound do in osu!.
pub fn lane_tile_tip(icon: LaneIcon) -> Option<&'static str> {
    match icon {
        LaneIcon::Normal => Some("Normal: the base sound of the hit. It plays on every hit."),
        icon if is_addition(icon) => Some("Addition (whistle / finish / clap): plays on top of the normal sound when the hit has it."),
        _ => None,
    }
}

/// The icon tile left of a lane's M and S, in the free space after the lane number: 24 px on a
/// lane, 16 px on its sample layers (which sit indented under it).
pub fn lane_tile_rect(header_left: f32, mid: f32, row_h: f32, layer: bool) -> eframe::egui::Rect {
    use eframe::egui::{Pos2, Rect, vec2};
    let tile_h = (row_h - 6.0).clamp(14.0, 24.0);
    if layer {
        Rect::from_center_size(Pos2::new(header_left + 42.0, mid), vec2(16.0, tile_h.min(16.0)))
    } else {
        Rect::from_center_size(Pos2::new(header_left + 46.0, mid), vec2(24.0, tile_h))
    }
}

/// Paints a lane's icon tile. An addition gets a small "+" badge in the tile's top-right corner.
pub fn paint_lane_tile(painter: &eframe::egui::Painter, tile: eframe::egui::Rect, icon: LaneIcon, fill: eframe::egui::Color32, ink: eframe::egui::Color32) {
    use eframe::egui::{Pos2, Rect, Stroke, vec2};
    let small = tile.width() < 20.0;
    painter.rect_filled(tile, crate::theme::RADIUS_SMALL, fill);
    let icon_side = (tile.height() - 6.0).clamp(if small { 9.0 } else { 10.0 }, 14.0);
    draw_lane_icon(painter, Rect::from_center_size(tile.center(), vec2(icon_side, icon_side)), icon, ink);
    if is_addition(icon) {
        let p = crate::theme::palette();
        let r = if small { 4.0 } else { 4.5 };
        let c = Pos2::new(tile.right() - r + 2.0, tile.top() + r - 2.0);
        painter.circle(c, r, p.accent, Stroke::new(1.0, fill));
        let (arm, plus) = (r - 1.5, Stroke::new(1.3, p.accent_ink));
        painter.hline((c.x - arm)..=(c.x + arm), c.y, plus);
        painter.vline(c.x, (c.y - arm)..=(c.y + arm), plus);
    }
}

/// `laneHeaderModel` caption: the resolved sample filename shown under the lane title when not in
/// Drums view, non-empty, and distinct from the displayed title (`name`).
pub fn lane_caption(sample: Option<&str>, title: &str, drum: bool) -> Option<String> {
    if drum {
        return None;
    }
    let sample = sample.map(str::trim).filter(|s| !s.is_empty())?;
    (sample != title).then(|| sample.to_string())
}

/// `mixSampleName`: dawsu!'s mixed samples are named by a 64-character hash; "Mix" and its first 6
/// digits read better ("Mix 0a1b2c", "Mix abcdef · 2"). `None` for any other file. Matches
/// `/^dawsu-mix-([0-9a-f]{6})[0-9a-f]*(?:-(\d+))?\.\w+$/i`.
pub fn mix_sample_name(file: &str) -> Option<String> {
    let rest = file.get(..10).filter(|p| p.eq_ignore_ascii_case("dawsu-mix-")).map(|_| &file[10..])?;
    let (stem, ext) = rest.rsplit_once('.')?;
    if ext.is_empty() || !ext.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return None;
    }
    let hex_end = stem.bytes().position(|b| !b.is_ascii_hexdigit()).unwrap_or(stem.len());
    let (hex, tail) = stem.split_at(hex_end);
    if hex.len() < 6 {
        return None;
    }
    let number = match tail.strip_prefix('-') {
        None if tail.is_empty() => None,
        Some(n) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => Some(n),
        _ => return None,
    };
    Some(format!("Mix {}", &hex[..6]) + &number.map(|n| format!(" · {n}")).unwrap_or_default())
}

fn capitalise(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

pub fn folder_name(group: &str) -> &str {
    match group {
        "normal" => "Normal set",
        "soft" => "Soft set",
        "drum" => "Drum set",
        other => other,
    }
}

/// One header row: a sample-set folder with its lane count, or a lane (an index into the rows).
#[derive(Clone, Debug, PartialEq)]
pub enum HeaderRow {
    Folder {
        group: String,
        count: usize,
    },
    Lane(usize),
    /// The Drums view's drum with no lane: its name, and its row in Drum Map Setup.
    Drum {
        name: String,
        index: Option<usize>,
    },
    /// A label row with no lane: "Other lanes in this map" above the lanes with hits that default
    /// hitsound mode or the drum map does not list (build 3 findings 73, 40).
    Divider,
}

impl crate::timeline::Lanes {
    pub(crate) fn from_scene(scene: &SceneSnapshot) -> Self {
        let overview = scene.moments.hits_by_time().map(|(time, volume, hits)| (time, volume, hits.map(|h| h.row).collect())).collect();
        let rendered = scene.lanes.iter().enumerate().filter_map(|(i, lane)| lane.rendered.then_some(i)).collect();
        Self { overview, rendered, ..Self::default() }
    }

    /// A folded row can include both original and rendered samples. Don't guess
    /// which one the pointer is over when they share the row.
    pub(crate) fn is_rendered(&self, row: &crate::timeline::Row) -> bool {
        !row.members.is_empty() && row.members.iter().all(|i| self.rendered.contains(i))
    }

    pub(crate) fn name_tip(&self, ui: &mut eframe::egui::Ui, row: &crate::timeline::Row) {
        ui.label(&row.name);
        // An unfolded drum's lane has the drum's name; the tip says which sound it plays.
        if let Some(sound) = row.main_sound_name().filter(|sound| *sound != row.name) {
            ui.label(sound);
        }
        if self.is_rendered(row) {
            ui.label(crate::timeline_info_line::RENDERED_TIP);
        }
        if let Some(sample) = &row.caption {
            ui.label(sample);
        }
        ui.label("Double-click to hear the sample");
    }

    /// The scene rows of the lanes on the screen, from top to bottom.
    pub(crate) fn shown(&self) -> Vec<usize> {
        self.shown_at().map(|i| self.rows[i].scene_row).collect()
    }

    /// The layers of the folded families, each with the main lane that shows its hits, as scene rows.
    /// An unfolded kit piece's lane has only its main sound's hits.
    pub(crate) fn folded(&self, scene: &SceneSnapshot) -> Vec<(usize, usize)> {
        let mut folded = Vec::new();
        for main in self.rows.iter().filter(|row| row.family_head && (row.piece.is_none() || row.is_folded_piece())) {
            let layers = scene.lanes.iter().enumerate().filter(|(row, lane)| *row != main.scene_row && main.member_colour_keys.contains(&lane.colour_key));
            folded.extend(layers.map(|(row, _)| (row, main.scene_row)));
        }
        folded
    }

    /// The scene row of the next other lane shown under `rows[row]`: two drums can share a lane.
    pub(crate) fn below(&self, row: usize) -> Option<usize> {
        let mut shown = self.shown_at().skip_while(|&i| i != row).map(|i| self.rows[i].scene_row);
        let own = shown.next()?;
        shown.find(|&other| other != own)
    }

    fn shown_at(&self) -> impl Iterator<Item = usize> + '_ {
        self.header.iter().filter_map(|h| if let HeaderRow::Lane(i) = h { Some(*i) } else { None })
    }
}

/// Slider-body lanes (`sliderslide`, `sliderwhistle`, `slidertick`) belong to the dedicated
/// `Slider sounds` drawer below `Song · objects`, not the main Hitsounds editing lane list.
pub fn is_slider_body_lane(lane: &SceneLane) -> bool {
    let is_slider_key = |key: &str| key.starts_with("Standard {") && key.contains("sound: Slider(");
    is_slider_key(&lane.source_key) || is_slider_key(&lane.key)
}

/// Tauri `savedLaneRows`: `rows` stably sorted by each lane's place in the saved lane order (by
/// colour key); lanes the order does not name go after the named ones, in their scene order.
pub fn saved_order(scene: &SceneSnapshot, mut rows: Vec<usize>) -> Vec<usize> {
    rows.retain(|&row| scene.lanes.get(row).is_none_or(|l| !is_slider_body_lane(l)));
    let saved = scene.lane_layout.as_ref().map_or(&[][..], |l| l.lane_order());
    if saved.is_empty() {
        return rows;
    }
    let rank = |row: &usize| scene.lanes.get(*row).and_then(|l| saved.iter().position(|k| *k == l.colour_key)).unwrap_or(saved.len());
    rows.sort_by_key(rank);
    rows
}

/// Tauri `familyOrder`: numbered layers sit directly under their family's main lane (lane 1, else
/// its first lane 0), by number; a layer without a shown main lane stays where it is.
pub fn family_order(scene: &SceneSnapshot, rows: Vec<usize>) -> Vec<usize> {
    let lane = |row: usize| scene.lanes.get(row);
    let mut mains: Vec<(&str, usize)> = Vec::new();
    for &row in &rows {
        let Some(l) = lane(row) else { continue };
        let Some(family) = l.family.as_deref() else { continue };
        let known = mains.iter().position(|m| m.0 == family);
        match (l.index, known) {
            (Some(1), Some(at)) => mains[at].1 = row,
            (Some(1), None) | (Some(0), None) => mains.push((family, row)),
            _ => {}
        }
    }
    let main_of = |row: usize| lane(row).and_then(|l| l.family.as_deref()).and_then(|f| mains.iter().find(|m| m.0 == f)).map(|m| m.1).filter(|&m| m != row);
    let mut ordered = Vec::with_capacity(rows.len());
    for &row in rows.iter().filter(|&&r| main_of(r).is_none()) {
        ordered.push(row);
        let mut layers: Vec<usize> = rows.iter().copied().filter(|&r| main_of(r) == Some(row)).collect();
        layers.sort_by_key(|&r| (lane(r).and_then(|l| l.index).unwrap_or(0), r));
        ordered.extend(layers);
    }
    ordered
}

/// The divider row's label.
pub const OTHER_LANES_LABEL: &str = "Other lanes in this map";

/// The divider group's name in the saved folded folders.
pub const OTHER_LANES_FOLDER: &str = "other";

/// The lanes under the divider: how many, and whether a click folded them away.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OtherLanes {
    pub count: usize,
    pub folded: bool,
}

/// Appends `others` after the listed rows: a [`HeaderRow::Divider`], then one header row each
/// unless they are `folded`. Nothing when `others` is empty.
pub fn append_other_lanes<R>(header: &mut Vec<HeaderRow>, rows: &mut Vec<R>, others: Vec<R>, folded: bool) -> OtherLanes {
    let count = others.len();
    if count > 0 {
        header.push(HeaderRow::Divider);
    }
    for row in others {
        if !folded {
            header.push(HeaderRow::Lane(rows.len()));
        }
        rows.push(row);
    }
    OtherLanes { count, folded }
}

/// Draws the divider with its lane count; a click folds or shows its lanes.
pub fn paint_other_lanes(
    ui: &eframe::egui::Ui,
    painter: &eframe::egui::Painter,
    rect: eframe::egui::Rect,
    others: OtherLanes,
    actions: &mut Vec<crate::timeline::Action>,
) {
    use eframe::egui::{Align2, FontId, Pos2, Role, Sense, WidgetInfo};
    let p = crate::theme::palette();
    let resp = ui.interact(rect, ui.scope_id().with("other-lanes-fold"), Sense::click());
    let label = format!("{OTHER_LANES_LABEL} ({})", others.count);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
    let ink = if resp.hovered() { p.text } else { p.muted };
    crate::chrome::chevron(painter, Pos2::new(rect.left() + 16.0, rect.center().y), !others.folded, ink);
    painter.text(Pos2::new(rect.left() + 26.0, rect.center().y), Align2::LEFT_CENTER, &label, FontId::proportional(13.0), ink);
    if resp.on_hover_text(if others.folded { "Show these lanes" } else { "Hide these lanes" }).clicked() {
        actions.push(crate::timeline::Action::ToggleFolder(OTHER_LANES_FOLDER.to_owned()));
    }
}

/// `groupedLaneRows` without folding: each folder in `folder_order` that has lanes, followed by its
/// lanes, then the lanes in no folder (map files).
pub fn header_rows(groups: &[Option<&str>], folder_order: &[&str]) -> Vec<HeaderRow> {
    let mut rows = Vec::new();
    for &folder in folder_order {
        let lanes: Vec<usize> = (0..groups.len()).filter(|&i| groups[i] == Some(folder)).collect();
        if lanes.is_empty() {
            continue;
        }
        rows.push(HeaderRow::Folder { group: folder.to_string(), count: lanes.len() });
        rows.extend(lanes.into_iter().map(HeaderRow::Lane));
    }
    rows.extend((0..groups.len()).filter(|&i| groups[i].is_none_or(|g| !folder_order.contains(&g))).map(HeaderRow::Lane));
    rows
}

/// Draws one of Tauri's 7 16×16 lane icons (`lib/lanes.js` `laneIcons`) scaled cleanly to `rect`.
pub fn draw_lane_icon(painter: &eframe::egui::Painter, rect: eframe::egui::Rect, kind: LaneIcon, colour: eframe::egui::Color32) {
    use eframe::egui::{Pos2, Shape, Stroke};
    let side = rect.width().min(rect.height()).max(1.0);
    let s = side / 16.0;
    let origin = Pos2::new(rect.center().x - 8.0 * s, rect.center().y - 8.0 * s);
    let pt = |x: f32, y: f32| Pos2::new(origin.x + x * s, origin.y + y * s);
    let ink = Stroke::new((1.6 * s).clamp(1.2, 1.8), colour);
    let arc = |cx: f32, cy: f32, rx: f32, ry: f32, a0: f32, a1: f32, steps: usize| -> Vec<Pos2> {
        (0..=steps)
            .map(|i| {
                let t = i as f32 / steps as f32;
                let a = a0 + (a1 - a0) * t;
                pt(cx + rx * a.cos(), cy + ry * a.sin())
            })
            .collect()
    };
    match kind {
        LaneIcon::Normal => {
            painter.circle_stroke(pt(8.0, 8.0), 5.5 * s, ink);
            painter.circle_filled(pt(8.0, 8.0), 1.4 * s, colour);
        }
        LaneIcon::Whistle => {
            let mut top = vec![pt(2.5, 6.0)];
            top.extend(arc(10.0, 4.0, 2.0, 2.0, std::f32::consts::FRAC_PI_2, -std::f32::consts::PI, 12));
            painter.add(Shape::line(top, ink));
            let mut bot = vec![pt(2.5, 10.0)];
            bot.extend(arc(12.0, 12.0, 2.0, 2.0, -std::f32::consts::FRAC_PI_2, std::f32::consts::PI, 12));
            painter.add(Shape::line(bot, ink));
            painter.line_segment([pt(2.5, 8.0), pt(6.5, 8.0)], ink);
        }
        LaneIcon::Finish => {
            let pts: Vec<Pos2> = (0..24)
                .map(|i| {
                    let a = i as f32 * std::f32::consts::TAU / 24.0;
                    pt(8.0 + 6.0 * a.cos(), 9.5 + 2.2 * a.sin())
                })
                .collect();
            painter.add(Shape::closed_line(pts, ink));
            painter.line_segment([pt(8.0, 7.3), pt(8.0, 3.0)], ink);
        }
        LaneIcon::Clap => {
            let mut f1 = vec![pt(5.5, 9.0)];
            f1.extend(arc(6.5, 4.0, 1.0, 1.0, std::f32::consts::PI, std::f32::consts::TAU, 8));
            f1.push(pt(7.5, 8.0));
            painter.add(Shape::line(f1, ink));
            let mut f2 = vec![pt(7.5, 7.5)];
            f2.extend(arc(8.5, 3.0, 1.0, 1.0, std::f32::consts::PI, std::f32::consts::TAU, 8));
            f2.push(pt(9.5, 7.5));
            painter.add(Shape::line(f2, ink));
            let mut palm = vec![pt(9.5, 7.0)];
            palm.extend(arc(10.5, 4.5, 1.0, 1.0, std::f32::consts::PI, std::f32::consts::TAU, 8));
            palm.extend(arc(7.5, 10.0, 4.0, 4.0, 0.0, std::f32::consts::FRAC_PI_2, 8));
            palm.push(pt(7.0, 14.0));
            palm.extend(arc(7.0, 10.5, 3.5, 3.5, std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2 + 0.93, 6));
            palm.push(pt(2.5, 10.3));
            palm.extend(arc(3.3, 9.7, 1.0, 1.0, 2.5, 5.64, 6));
            palm.push(pt(5.5, 11.0));
            painter.add(Shape::line(palm, ink));
        }
        LaneIcon::Slide => {
            let cubic = |p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), p3: (f32, f32), steps: usize| -> Vec<Pos2> {
                (0..=steps)
                    .map(|i| {
                        let t = i as f32 / steps as f32;
                        let u = 1.0 - t;
                        let x = u * u * u * p0.0 + 3.0 * u * u * t * p1.0 + 3.0 * u * t * t * p2.0 + t * t * t * p3.0;
                        let y = u * u * u * p0.1 + 3.0 * u * u * t * p1.1 + 3.0 * u * t * t * p2.1 + t * t * t * p3.1;
                        pt(x, y)
                    })
                    .collect()
            };
            let mut wave = cubic((2.0, 9.5), (4.0, 6.0), (6.0, 6.0), (8.0, 9.5), 10);
            wave.extend(cubic((8.0, 9.5), (10.0, 13.0), (12.0, 13.0), (14.0, 9.5), 10).into_iter().skip(1));
            painter.add(Shape::line(wave, ink));
        }
        LaneIcon::Tick => {
            painter.circle_filled(pt(8.0, 8.0), 2.2 * s, colour);
        }
        LaneIcon::File => {
            painter.add(Shape::closed_line(vec![pt(4.0, 2.5), pt(9.0, 2.5), pt(12.0, 5.5), pt(12.0, 13.5), pt(4.0, 13.5)], ink));
            for (x, y0, y1) in [(6.5, 11.0, 9.0), (8.5, 11.5, 8.0), (10.5, 11.0, 9.5)] {
                painter.line_segment([pt(x, y0), pt(x, y1)], ink);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Recorded from the original: `laneSound` in ui/src/editor/lanes.js, run with Node on
    /// scene-shaped lanes (2026-11-29): ((name, group, index, family), (header name, tag, icon)).
    #[test]
    fn normal_slide_tick_and_file_are_not_additions() {
        for icon in [LaneIcon::Normal, LaneIcon::Slide, LaneIcon::Tick, LaneIcon::File] {
            assert!(!is_addition(icon), "{icon:?}");
        }
    }

    /// Every lane, its sample layers too, shows its kind in a tile that says what it does; the
    /// layer's smaller tile sits in the gap between the lane number and its indented M.
    #[test]
    fn every_lane_and_layer_gets_an_icon_tile_that_explains_its_kind() {
        assert!(lane_tile_tip(LaneIcon::Normal).unwrap().starts_with("Normal: the base sound"));
        for icon in [LaneIcon::Whistle, LaneIcon::Finish, LaneIcon::Clap] {
            assert!(lane_tile_tip(icon).unwrap().starts_with("Addition (whistle / finish / clap)"), "{icon:?}");
        }
        for row_h in [16.0, 30.0, 48.0] {
            let (lane, layer) = (lane_tile_rect(0.0, 20.0, row_h, false), lane_tile_rect(0.0, 20.0, row_h, true));
            assert!(lane.left() >= 30.0 && lane.right() <= 62.0, "the lane tile sits between the number and M: {lane:?}");
            assert!(layer.left() >= 30.0 && layer.right() <= 54.0, "the layer tile sits between the number and its indented M: {layer:?}");
            assert!(layer.width() < lane.width() && layer.height() <= row_h, "a layer's tile is the smaller one");
        }
    }

    #[test]
    fn lane_sound_matches_the_js() {
        for ((name, group, index, family), (want_name, want_set, want_icon)) in CASES {
            let got = lane_sound(name, group, index, family);
            assert_eq!((got.name.as_str(), got.set.as_str(), got.icon), (want_name, want_set, want_icon), "{name}");
        }
        // Unknown family in a known set falls back to the File icon.
        let unknown = lane_sound("soft-custom", Some("soft"), Some(1), Some("soft-unknown"));
        assert_eq!(unknown, LaneSound { name: "soft-custom".into(), set: "Soft".into(), icon: LaneIcon::File });
    }

    #[test]
    fn lane_caption_shows_distinct_sample_filename_outside_drum_view() {
        assert_eq!(lane_caption(Some("soft-hitclap.wav"), "Clap", false).as_deref(), Some("soft-hitclap.wav"));
        assert_eq!(lane_caption(Some("drum-hitnormal.wav"), "Normal", false).as_deref(), Some("drum-hitnormal.wav"));
        assert_eq!(lane_caption(None, "Normal", false), None, "skin sample has no file subtitle");
        assert_eq!(lane_caption(Some("   "), "Normal", false), None, "blank sample ignored");
        assert_eq!(lane_caption(Some("kick.wav"), "kick.wav", false), None, "file lane matching title omits duplicate caption");
        assert_eq!(lane_caption(Some("kick.wav"), "Big Kick", false).as_deref(), Some("kick.wav"), "renamed file lane shows its filename");
        assert_eq!(lane_caption(Some("dawsu-mix-0a1b2c.wav"), "Mix 0a1b2c", false).as_deref(), Some("dawsu-mix-0a1b2c.wav"));
        assert_eq!(lane_caption(Some("soft-hitclap.wav"), "Snare", true), None, "drum view omits sample subtitle");
    }

    #[test]
    fn mix_names_follow_the_js_pattern() {
        assert_eq!(mix_sample_name("DAWSU-MIX-ABCDEF.wav").as_deref(), Some("Mix ABCDEF"));
        assert_eq!(mix_sample_name("dawsu-mix-abcde.wav"), None, "fewer than 6 hex digits");
        assert_eq!(mix_sample_name("dawsu-mix-abcdef-x.wav"), None);
        assert_eq!(mix_sample_name("dawsu-mix-abcdef"), None, "no extension");
        assert_eq!(mix_sample_name("kick.wav"), None);
    }

    #[test]
    fn folders_come_in_order_with_their_lanes_then_the_loose_files() {
        let groups = [Some("drum"), None, Some("soft"), Some("soft")];
        assert_eq!(
            header_rows(&groups, &["normal", "soft", "drum"]),
            [
                HeaderRow::Folder { group: "soft".into(), count: 2 },
                HeaderRow::Lane(2),
                HeaderRow::Lane(3),
                HeaderRow::Folder { group: "drum".into(), count: 1 },
                HeaderRow::Lane(0),
                HeaderRow::Lane(1),
            ]
        );
    }

    #[test]
    fn other_lanes_follow_a_divider_and_none_adds_no_divider() {
        let (mut header, mut rows) = (vec![HeaderRow::Lane(0)], vec!["skin"]);
        append_other_lanes(&mut header, &mut rows, Vec::new(), false);
        assert_eq!(header, [HeaderRow::Lane(0)]);
        append_other_lanes(&mut header, &mut rows, vec!["index 2", "file"], false);
        assert_eq!(header, [HeaderRow::Lane(0), HeaderRow::Divider, HeaderRow::Lane(1), HeaderRow::Lane(2)]);
        let (mut header, mut rows) = (vec![HeaderRow::Lane(0)], vec!["kick"]);
        let others = append_other_lanes(&mut header, &mut rows, vec!["index 2", "file"], true);
        assert_eq!((header.len(), rows.len(), others), (2, 3, OtherLanes { count: 2, folded: true }), "folded lanes keep their hits and lose their rows");
        assert_eq!(rows, ["kick", "index 2", "file"]);
    }

    /// (name, group, index, family) of a scene lane.
    type Lane = (&'static str, Option<&'static str>, Option<u32>, Option<&'static str>);
    const CASES: [(Lane, (&str, &str, LaneIcon)); 13] = [
        (("soft-hitnormal", Some("soft"), Some(0), Some("soft-hitnormal")), ("Normal", "Soft · skin", LaneIcon::Normal)),
        (("soft-hitnormal", Some("soft"), Some(1), Some("soft-hitnormal")), ("Normal", "Soft", LaneIcon::Normal)),
        (("soft-hitclap2", Some("soft"), Some(2), Some("soft-hitclap")), ("Clap 2", "Soft", LaneIcon::Clap)),
        (("drum-hitnormal", Some("drum"), Some(0), Some("drum-hitnormal")), ("Normal", "Drum · skin", LaneIcon::Normal)),
        (("normal-hitwhistle3", Some("normal"), Some(3), Some("normal-hitwhistle")), ("Whistle 3", "Normal", LaneIcon::Whistle)),
        (("drum-hitfinish", Some("drum"), Some(1), Some("drum-hitfinish")), ("Finish", "Drum", LaneIcon::Finish)),
        (("soft-sliderslide", Some("soft"), Some(0), Some("soft-sliderslide")), ("Slide", "Soft · skin", LaneIcon::Slide)),
        (("normal-sliderwhistle2", Some("normal"), Some(2), Some("normal-sliderwhistle")), ("Slide whistle 2", "Normal", LaneIcon::Whistle)),
        (("drum-slidertick", Some("drum"), Some(0), Some("drum-slidertick")), ("Tick", "Drum · skin", LaneIcon::Tick)),
        (("soft-hitclap12", Some("soft"), Some(12), Some("soft-hitclap")), ("Clap 12", "Soft", LaneIcon::Clap)),
        (("kick.wav", None, None, None), ("kick.wav", "File", LaneIcon::File)),
        (("dawsu-mix-0a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f9.wav", None, None, None), ("Mix 0a1b2c", "Mix", LaneIcon::File)),
        (("dawsu-mix-abcdef00112233445566778899aabbccddeeff00112233445566778899aabb-2.ogg", None, None, None), ("Mix abcdef · 2", "Mix", LaneIcon::File)),
    ];
}
