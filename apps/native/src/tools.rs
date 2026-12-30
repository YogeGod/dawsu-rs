//! Tools and snap (MAP.md W2-1): the tool pills, Snap with its divisor and mode, and the pointer
//! events the timeline sends to the editor's tools. The tools themselves are the editor's
//! (`Application::pointer_in_view`), the same ones the Tauri canvas drives.

use dawsu_application::{Application, PointerPhase, view::SceneSnapshot};
use dawsu_editor::{
    tempo::SnapMode,
    tools::{PointerButton, PointerInput, PointerSurface, ToolKind},
};
use dawsu_foundation::SongTime;
use eframe::egui;

/// Active mouse/toolbar tool inside the Keysounds piano-roll tab (Cubase Key Editor layout:
/// `1 Select`, `2 Scissor`, `3 Draw` with Pencil, `4 Erase`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum KeysoundTool {
    #[default]
    Select,
    Split,
    Draw,
    Erase,
}

impl KeysoundTool {
    pub const ALL: [Self; 4] = [Self::Select, Self::Split, Self::Draw, Self::Erase];

    pub fn label(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Split => "Scissor",
            Self::Draw => "Draw",
            Self::Erase => "Erase",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Select => "MousePointer2",
            Self::Split => "Scissors",
            Self::Draw => "Pencil",
            Self::Erase => "Eraser",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Select => "Select / move / resize notes (1, Alt draw, Ctrl+Alt copy-drag)",
            Self::Split => "Split note at cursor / snap (2, Alt+click split repeated)",
            Self::Draw => "Draw note with Pencil (3)",
            Self::Erase => "Erase notes (4)",
        }
    }
}

/// A tool's name as its pill shows it.
pub fn name(kind: ToolKind) -> &'static str {
    pills().into_iter().find(|(k, _)| *k == kind).map_or("Select", |(_, name)| name)
}

/// The tool pills: every tool of the editor, in its own order.
pub fn pills() -> [(ToolKind, &'static str); 7] {
    ToolKind::ALL.map(|kind| {
        (
            kind,
            match kind {
                ToolKind::Select => "Select",
                ToolKind::Grab => "Grab",
                ToolKind::Range => "Range",
                ToolKind::Draw => "Draw",
                ToolKind::Erase => "Erase",
                ToolKind::Mute => "Mute",
                ToolKind::Ramp => "Ramp",
            },
        )
    })
}

/// The ▾ pill's tooltip: the active overflow tool's name, if any, then "More tools". No key:
/// tapping 4 picks Erase (`quasimode.rs`), so "(4)" would send the user to the wrong tool.
fn more_tools_tip(active_other: Option<&str>) -> String {
    match active_other {
        Some(tool) => format!("{tool}, More tools"),
        None => "More tools".to_string(),
    }
}

/// The tool pills and Snap, with a `compact` icon-only mode for Tools, Audition/Object lines, and
/// Playhead while keeping `Vol` (`insert_volume_well`, immediately after Tools per `M2`) and `Snap`
/// full. In Keysounds mode `1 Select | 2 Scissor | 3 Draw (Pencil) | 4 Erase` appear independently of
/// Hitsounds/Drums tools. Returns whether lane options changed.
#[expect(clippy::too_many_arguments, reason = "the ribbon's groups, each owned elsewhere")]
pub fn show_compact(
    ui: &mut egui::Ui,
    app: &mut Application,
    scene: Option<&SceneSnapshot>,
    keys: bool,
    keys_tool: &mut KeysoundTool,
    group: Option<crate::snap::Group>,
    lanes: &crate::timeline::Lanes,
    lane_options: &mut crate::popovers::LaneOptions,
    follow: &mut crate::follow_ui::FollowState,
    compact: bool,
    vis: crate::workspace_preset::RibbonVisibility,
) -> bool {
    let mut lanes_changed = false;
    let viewport_w = ui.ctx().content_rect().width();
    // At half width the panel buttons have moved down. Use the space for labelled tools.
    let labelled = crate::strip::separate_panel_row(ui.ctx()) && viewport_w >= 935. && !keys && !app.preferences().compact_toolbar && app.drum_vst().is_none();
    let gap = if labelled {
        5.
    } else if vis.tight {
        crate::theme::SPACE_XS
    } else if viewport_w < 1680.0 || vis.drum_instrument || keys {
        crate::theme::CONTROL_GAP
    } else {
        11.
    };
    crate::controls::enabled_ui(ui, app.document().is_some(), |ui| {
        if keys {
            let kt_r = ui
                .scope(|ui| {
                    crate::toolbar_groups::group(ui, "keysound-tools", "Tools", compact, gap, |ui, compact| {
                        crate::ribbon::group_row(ui, |ui| {
                            for kind in KeysoundTool::ALL {
                                if tool_button(ui, kind.icon(), kind.label(), *keys_tool == kind, compact, false).on_hover_text(kind.hint()).clicked() {
                                    *keys_tool = kind;
                                }
                            }
                        })
                    });
                })
                .response
                .rect;
            crate::tour_targets::record(ui.ctx(), crate::tour_targets::TourTarget::RibbonTools, kt_r);
        } else {
            let tool = app.tool();
            // Each tool's description and key come from its catalogue command, so the key preset applies.
            let shortcuts = app.shortcuts();
            let hint = |kind: ToolKind| {
                let id = kind.command().id;
                shortcuts.iter().find(|(c, _, _)| *c == id).map(|(_, about, keys)| crate::status::tool_title(about, keys.first().map(String::as_str)))
            };
            let hints: Vec<(ToolKind, String)> = pills().iter().map(|(k, _)| (*k, hint(*k).unwrap_or_default())).collect();
            drop(shortcuts);
            let hint = |kind: ToolKind| hints.iter().find(|(k, _)| *k == kind).map(|(_, t)| t.clone());
            // Tauri's tool well: Select, Draw and Erase, then ▾ for the others (the current one shown by
            // its icon when it is one of them), in a black well of 26 px pills.
            let icon_of = |kind: ToolKind| match kind {
                ToolKind::Select => "MousePointer2",
                ToolKind::Grab => "Hand",
                ToolKind::Range => "Scan",
                ToolKind::Draw => "Pencil",
                ToolKind::Erase => "Eraser",
                ToolKind::Mute => "VolumeX",
                ToolKind::Ramp => "TrendingUp",
            };
            let main = [ToolKind::Select, ToolKind::Draw, ToolKind::Erase];
            let tools_r = ui
                .scope(|ui| {
                    crate::toolbar_groups::group(ui, "tools", "Tools", compact && !labelled, gap, |ui, compact| {
                        crate::ribbon::group_row(ui, |ui| {
                            for (kind, label) in pills().into_iter().filter(|(k, _)| main.contains(k)) {
                                if tool_button(ui, icon_of(kind), label, tool == kind, compact, false).on_hover_text(hint(kind).unwrap_or_default()).clicked() {
                                    app.set_tool(kind);
                                }
                            }
                            let other = !main.contains(&tool);
                            let tip = more_tools_tip(other.then(|| name(tool)));
                            let more_pill = crate::chrome::Pill {
                                font: if compact { 11.0 } else { 12.0 },
                                icon_size: 13.0,
                                lit: true,
                                ..crate::chrome::Pill::new(other.then(|| icon_of(tool)), "▾", other)
                            };
                            // Keep the overflow arrow visible (`pill_compact` never hides text when `icon.is_none()`,
                            // and when an overflow tool is active we also keep `"▾"` beside its icon).
                            let more = crate::chrome::pill_compact(ui, more_pill, compact && !other).on_hover_text(tip);
                            egui::Popup::menu(&more).show(|ui| {
                                crate::theme::menu(ui);
                                for (kind, label) in pills().into_iter().filter(|(k, _)| !main.contains(k)) {
                                    if ui.add(egui::Button::selectable(tool == kind, label)).on_hover_text(hint(kind).unwrap_or_default()).clicked() {
                                        app.set_tool(kind);
                                        ui.close();
                                    }
                                }
                            });
                        })
                    });
                })
                .response
                .rect;
            crate::tour_targets::record(ui.ctx(), crate::tour_targets::TourTarget::RibbonTools, tools_r);
        }
        if !keys && let Some(s) = scene {
            ui.add_space(gap);
            let vol_r = ui
                .scope(|ui| {
                    crate::toolbar_groups::group(ui, "vol", "Vol", compact, gap, |ui, compact| {
                        insert_volume_well(ui, app, s.insert_volume, s.insert_volume_match, compact)
                    });
                })
                .response
                .rect;
            crate::tour_targets::record(ui.ctx(), crate::tour_targets::TourTarget::RibbonVolume, vol_r);
        }
        ui.add_space(gap);
        if vis.audition || vis.object_lines {
            let aud_r = ui
                .scope(|ui| {
                    crate::toolbar_groups::group(ui, "audition", "Audition", compact && !labelled, gap, |ui, compact| {
                        audition_well(ui, app, vis.audition, vis.object_lines, compact, compact || !keys || viewport_w < 1680.)
                    });
                })
                .response
                .rect;
            crate::tour_targets::record_union(ui.ctx(), crate::tour_targets::TourTarget::RibbonAuditionPlayhead, aud_r);
            ui.add_space(gap);
        }
        if vis.playhead {
            let ph_r = ui
                .scope(|ui| {
                    crate::toolbar_groups::group(ui, "playhead", "Playhead", compact, gap, |ui, compact| {
                        crate::transport::playhead_group_compact(ui, app, follow, compact)
                    });
                })
                .response
                .rect;
            crate::tour_targets::record_union(ui.ctx(), crate::tour_targets::TourTarget::RibbonAuditionPlayhead, ph_r);
            ui.add_space(gap);
        }
        let Some(scene) = scene else { return };
        let mode = match scene.snap_mode {
            "objects" => SnapMode::Objects,
            "relative" => SnapMode::GridRelative,
            _ => SnapMode::Grid,
        };
        let (mut on, mut objects) = (scene.snap, mode == SnapMode::Objects);
        let beats = scene.beats.max(1);
        // Tauri `followGroup`: the wheel's group while it has the snap, else the snap's own.
        let group = crate::snap::next_group(group, beats, scene.divisor);
        let value_menu = labelled || crate::ribbon::small_row(ui);
        let bar_menu = value_menu && crate::snap::WHOLE_BEATS[1..].contains(&beats);
        let compact_snap = vis.narrow_snap || viewport_w < 1680.0;
        let snap_scope = ui.scope(|ui| {
            crate::toolbar_groups::group(ui, "snap", "Snap", compact, gap, |ui, compact| {
                crate::ribbon::group_row(ui, |ui| {
                    // The rows with the divisor on the menu button have no room to spare: Triplets takes it.
                    ui.add_space(if value_menu {
                        0.0
                    } else if compact {
                        if keys { 1.0 } else { 2.0 }
                    } else if compact_snap {
                        2.0
                    } else if viewport_w < 2040.0 {
                        4.0
                    } else {
                        6.0
                    });
                    let p = crate::theme::palette();
                    // Narrow: the divisor (1/5, 1/7 …) reads without hover, in the word's place.
                    let word = if compact_snap && !value_menu { crate::snap::spacing_label(beats, scene.divisor) } else { "Snap".to_owned() };
                    let word_color = if on && !(compact_snap && objects) { p.secondary } else { p.muted };
                    let word_resp = ui.add(
                        egui::Label::new(egui::RichText::new(word).size(if crate::ribbon::small_row(ui) { 11. } else { 13. }).color(word_color))
                            .sense(egui::Sense::click()),
                    );
                    if compact_snap {
                        let divisor_label = format!("Snap {}", crate::snap::spacing_label(beats, scene.divisor));
                        word_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, !objects, &divisor_label));
                    }
                    if word_resp.on_hover_text("Snap on or off").clicked() {
                        on = !on;
                    }
                    ui.add_space(if value_menu {
                        0.0
                    } else if compact {
                        if keys { 1.0 } else { 2.0 }
                    } else if compact_snap {
                        2.0
                    } else if viewport_w < 2040.0 {
                        3.0
                    } else {
                        5.0
                    });
                    let slider_w = if crate::ribbon::small_row(ui) && viewport_w >= 600. {
                        crate::snap::COMPACT_SLIDER_WIDTH
                    } else if vis.narrow_snap {
                        crate::snap::NARROW_SLIDER_WIDTH
                    } else if viewport_w < 1680.0 || keys && viewport_w < 2040.0 {
                        // Keysounds has more groups: with the short slider they keep their labels.
                        76.0
                    } else if viewport_w < 2040.0 {
                        96.0
                    } else {
                        crate::snap::SLIDER_WIDTH
                    };
                    // Snap mode Objects snaps only to hit objects: the divisor slider shows, grayed out.
                    let picked =
                        crate::controls::enabled_ui(ui, !objects, |ui| crate::snap::slider(ui, beats, scene.divisor, scene.snap, group, slider_w)).inner;
                    ui.add_space(if compact_snap || keys { 0.0 } else { 4.0 });
                    let triplets = group == crate::snap::Group::Triplets;
                    let toggled = crate::controls::enabled_ui(ui, !objects && !app.is_busy(), |ui| {
                        let r = crate::snap::triplets_button(ui, triplets, compact || compact_snap || keys);
                        if objects { r.on_disabled_hover_text(crate::grid::GRID_SNAP_OFF_TIP) } else { r }.clicked()
                    })
                    .inner;
                    let picked = if toggled { Some((1, crate::popovers::triplet_divisor(!triplets))) } else { picked };
                    ui.add_space(if value_menu {
                        0.0
                    } else if compact {
                        if keys { 1.0 } else { 2.0 }
                    } else if compact_snap {
                        2.0
                    } else if viewport_w < 2040.0 {
                        if keys { 0.0 } else { 4.0 }
                    } else {
                        6.0
                    });
                    let title = if objects {
                        "Snapping to beatmap objects. Click to switch to beat grid."
                    } else {
                        "Snapping to beat grid. Click to snap to beatmap objects."
                    };
                    let pill = if objects { "Objects" } else { "Grid" };
                    // Bound the Objects pill to the same footprint as Grid in the single row.
                    if value_menu {
                        ui.spacing_mut().button_padding.x = 2.;
                    }
                    let (fill, stroke, ink) = if objects { crate::ribbon::active_face(&p) } else { (p.control, egui::Stroke::new(1.0, p.border), p.text) };
                    let text = egui::RichText::new(pill).size(if compact_snap { 11. } else { 13. }).family(crate::theme::semi_family()).color(ink);
                    let mode_w = if bar_menu {
                        30.
                    } else if compact {
                        if keys || crate::ribbon::small_row(ui) { 40.0 } else { 46.0 }
                    } else if compact_snap {
                        46.0
                    } else if viewport_w < 2040.0 {
                        50.0
                    } else {
                        59.0
                    };
                    let mode_button = if !objects && !vis.drum_instrument && !keys && (!compact_snap || value_menu && !bar_menu && viewport_w >= 600.) {
                        let (r, response) = ui.allocate_exact_size(
                            egui::vec2(
                                if labelled {
                                    51.
                                } else if compact_snap {
                                    47.
                                } else {
                                    68.
                                },
                                28.,
                            ),
                            egui::Sense::click(),
                        );
                        crate::chrome::squircle(ui.painter(), r, crate::theme::CONTROL, if response.hovered() { p.hover } else { fill }, stroke);
                        crate::chrome::draw(
                            ui,
                            "OverviewGrid",
                            r.left_center() + egui::vec2(if compact_snap { 9. } else { 14. }, 0.),
                            if compact_snap { 12. } else { 15. },
                            p.secondary,
                        );
                        ui.painter().text(
                            r.center() + egui::vec2(8., 0.),
                            egui::Align2::CENTER_CENTER,
                            pill,
                            crate::theme::semibold(if compact_snap { 11. } else { 13. }),
                            p.text,
                        );
                        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, pill));
                        response
                    } else {
                        ui.add(egui::Button::new(text).fill(fill).stroke(stroke).corner_radius(crate::theme::RADIUS_SMALL).min_size(egui::vec2(mode_w, 28.)))
                    };
                    if mode_button.on_hover_text(title).clicked() {
                        objects = !objects;
                    }
                    // The 1/4 chip needs room: a narrow toolbar shows the divisor in place of the word Snap.
                    if !compact_snap {
                        ui.add_space(if compact {
                            if keys { 1.0 } else { 2.0 }
                        } else if viewport_w < 2040.0 {
                            4.0
                        } else {
                            6.0
                        });
                        crate::controls::enabled_ui(ui, !objects, |ui| crate::snap::chip(ui, beats, scene.divisor));
                    }
                    ui.add_space(if value_menu {
                        0.0
                    } else if compact {
                        if keys { 0.0 } else { 1.0 }
                    } else if compact_snap {
                        1.0
                    } else if viewport_w < 2040.0 {
                        2.0
                    } else {
                        3.0
                    });
                    picked
                })
            })
        });
        crate::tour_targets::record(ui.ctx(), crate::tour_targets::TourTarget::RibbonSnap, snap_scope.response.rect);
        let picked = snap_scope.inner;
        let new_mode = if objects {
            SnapMode::Objects
        } else if mode == SnapMode::Objects {
            SnapMode::Grid
        } else {
            mode
        };
        let (beats, divisor) = picked.unwrap_or((beats, scene.divisor));
        if (on, divisor, new_mode) != (scene.snap, scene.divisor, mode) || beats != scene.beats.max(1) {
            app.set_snap_options(on, beats, divisor, new_mode);
        }
        // Grid options and Lane options (Tauri's popovers beside the snap).
        // They stay open while their controls are used, as Tauri's popovers do; a click outside closes them.
        let stay = || egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        // Room for the Snap group's grip, which the Grid options button would cover.
        ui.add_space(gap);
        // Keep both words in the space of the fraction on a single-row toolbar.
        let grid_label = if bar_menu {
            ui.spacing_mut().button_padding.x = 2.;
            let label = crate::snap::spacing_label(beats, divisor);
            egui::RichText::new(if beats == 4 { label.replace(' ', "\n") } else { label }).size(11.)
        } else if value_menu {
            ui.spacing_mut().button_padding.x = 4.;
            egui::RichText::new(crate::snap::spacing_label(beats, divisor))
        } else {
            egui::RichText::new("  ")
        };
        let (grid, _) = egui::containers::menu::MenuButton::new(grid_label).config(stay()).ui(ui, |ui| crate::popovers::grid_options(ui, app, scene));
        grid.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Grid options"));
        if !value_menu {
            crate::chrome::chevron(ui.painter(), grid.rect.center(), true, crate::theme::palette().secondary);
        }
        // Tauri's Lanes popover has no button: Filter lanes… (Ctrl+F) opens it with the filter
        // focused (ipc.js `shortcutAction` "filter"); a click outside closes it.
        let open_id = ui.scope_id().with("lane-options-open");
        // The press that opened it (the timeline corner's button) is not a click outside.
        // Keysounds has no sample lanes: the request is dropped there, never kept for later.
        let asked = app.requested_edit() == Some("filter");
        if asked {
            app.cancel_timeline_edit();
        }
        let opening = asked && !keys;
        if opening {
            ui.data_mut(|d| d.insert_temp(open_id, true));
            crate::popovers::request_focus_filter();
        }
        if !keys && ui.data(|d| d.get_temp::<bool>(open_id).unwrap_or(false)) {
            // Under the timeline corner's Lane options button, else under the grid.
            let corner = crate::timeline::corner::lane_options_anchor_id();
            let at = ui.data(|d| d.get_temp::<egui::Pos2>(corner)).unwrap_or(grid.rect.left_bottom() + egui::vec2(0.0, 4.0));
            let area = egui::Area::new(open_id.with("area"))
                .order(egui::Order::Foreground)
                .fixed_pos(at)
                .constrain_to(ui.ctx().content_rect().shrink(8.0))
                .show(ui.ctx(), |ui| {
                    crate::theme::popover().show(ui, |ui| lanes_changed = crate::popovers::lane_options(ui, app, scene, lanes, lane_options));
                });
            let outside = !opening && ui.input(|i| i.pointer.any_pressed()) && !area.response.contains_pointer();
            if outside || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                ui.data_mut(|d| d.remove::<bool>(open_id));
            }
        }
    });
    lanes_changed
}

/// A flat toolbar button. Labelled and compact variants share a hit target
/// with the same accessible name, including when a group is collapsed by hand.
fn tool_button(ui: &mut egui::Ui, icon: &str, label: &str, on: bool, compact: bool, raised: bool) -> egui::Response {
    use egui::{Stroke, vec2};
    let p = crate::theme::palette();
    let (active, outline, lit) = crate::ribbon::active_face(&p);
    let ink = if !ui.is_enabled() {
        crate::theme::off_ink(ui)
    } else if on {
        lit
    } else {
        p.secondary
    };
    let text = (!compact).then(|| ui.painter().layout_no_wrap(label.to_owned(), crate::theme::semibold(13.), ink));
    let roomy = ui.ctx().content_rect().width() >= 1680.;
    let pad = if roomy {
        if raised { 16. } else { 12. }
    } else if crate::strip::separate_panel_row(ui.ctx()) {
        6.
    } else {
        9.
    };
    let named = compact && label == "Select" && crate::ribbon::small_row(ui) && ui.ctx().content_rect().width() >= 600.;
    let width = text.as_ref().map_or(
        if named {
            66.
        } else if crate::ribbon::small_row(ui) {
            22.
        } else {
            25.
        },
        |g| g.size().x + 20. + 2. * pad,
    );
    let (rect, r) = ui.allocate_exact_size(vec2(width, 28.), egui::Sense::click());
    let fill = if on {
        active
    } else if r.hovered() {
        p.hover
    } else if raised {
        p.control
    } else {
        egui::Color32::TRANSPARENT
    };
    crate::chrome::squircle(ui.painter(), rect, crate::theme::CONTROL, fill, if on { outline } else { Stroke::NONE });
    if named {
        crate::chrome::draw(ui, icon, rect.left_center() + vec2(12., 0.), 15., ink);
        ui.painter().text(rect.center() + vec2(8., 0.), egui::Align2::CENTER_CENTER, label, crate::theme::semibold(12.5), ink);
    } else {
        let center = if compact { rect.center() } else { rect.left_center() + vec2(pad + 7., 0.) };
        crate::chrome::draw(ui, icon, center, 15., ink);
    }
    if let Some(text) = text {
        ui.painter().galley(rect.left_center() + vec2(pad + 20., -text.size().y * 0.5), text, ink);
    }
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), on, label));
    r
}

/// `Audition` and `Object lines` in one well (each only when `audition` / `object_lines`); the
/// ribbon and its narrow-window `…` menu share it.
pub(crate) fn audition_well(ui: &mut egui::Ui, app: &mut Application, audition: bool, object_lines: bool, compact: bool, compact_obj: bool) {
    crate::ribbon::group_row(ui, |ui| {
        let items: &[(&str, &str, &str, &str, bool)] = &[
            ("audition", "Audition", "Audition", "Audition when placing hits", audition),
            ("objectLines", "Object lines", "ObjectLines", "Show vertical lines at gameplay objects", object_lines),
        ];
        for &(id, label, icon, tip, shown) in items {
            if !shown {
                continue;
            }
            let on = crate::menus::toggle(app, id).unwrap_or(false);
            // Snap mode Objects: Object lines are always on, so the button shows on, grayed out.
            let forced = id == "objectLines" && crate::grid::object_lines_forced(app);
            let item_compact = if id == "objectLines" { compact_obj } else { compact };
            let mut pill = crate::controls::enabled_ui(ui, !forced, |ui| tool_button(ui, icon, label, on, item_compact, true)).inner.on_hover_text(tip);
            if forced {
                pill = pill.on_disabled_hover_text(crate::grid::OBJECT_LINES_FORCED_TIP);
            }
            if pill.clicked() {
                crate::menus::set_toggle(app, id, !on);
            }
        }
    });
}

/// Cubase Drum Editor Note Insert Velocity (`Insert Vol`) toolbar control: compact `5..=100%`
/// numeric DragValue plus a preset dropdown synced with `scene.insert_volume` / `app.set_insert_volume`.
/// Defaults to `Match hit (auto)` when opening a difficulty so drawing additions onto existing
/// circles/sliders inherits their green-line volume instead of triggering `VolumesDiffer` WAV mixes.
fn insert_volume_well(ui: &mut egui::Ui, app: &mut Application, current: i32, match_hit: bool, compact: bool) {
    const PRESETS: [(i32, &str); 4] = [(35, "35% Ghost"), (70, "70% Mid"), (85, "85% Loud"), (100, "100% Hard")];
    let p = crate::theme::palette();
    let label = if !compact && ui.ctx().content_rect().width() >= 2040.0 { "Insert Vol" } else { "Vol" };
    let tip = if match_hit { format!("Match the volume of the hit you draw on. Empty spots use {current}%.") } else { "Volume for new hits (5–100%)".into() };
    let mut vol = current.clamp(5, 100);
    crate::ribbon::group_row(ui, |ui| {
        if compact {
            ui.spacing_mut().interact_size.x = 30.0;
        }
        if crate::strip::separate_panel_row(ui.ctx()) {
            ui.spacing_mut().button_padding.x = 3.;
            if match_hit {
                ui.visuals_mut().override_text_color = Some(p.accent_text_on(p.toolbar_bg()));
            }
        } else {
            ui.add_space(if compact { 3.0 } else { 5.0 });
            ui.label(egui::RichText::new(label).size(13.0).color(if match_hit { p.accent_text_on(p.toolbar_bg()) } else { p.muted })).on_hover_text(&tip);
            ui.add_space(if compact { 2.0 } else { 3.0 });
        }
        let drag = egui::DragValue::new(&mut vol).range(5..=100).speed(0.5);
        let typed = std::cell::Cell::new(false);
        let drag = if match_hit {
            drag.update_while_editing(false).custom_formatter(|_, _| "Auto".to_owned()).custom_parser(|text| {
                let value = crate::volume_bubble::parse_volume_input(text).map(f64::from);
                typed.set(value.is_some());
                value
            })
        } else {
            drag.suffix("%")
        };
        let response = ui.add(drag).on_hover_text(tip);
        ui.ctx().accesskit_node_builder(response.id, |node| node.set_label("Insert volume"));
        if vol != current || typed.get() {
            app.set_insert_volume(vol);
        }
        let more = crate::chrome::pill(ui, crate::chrome::Pill { font: 11.0, height: 24.0, ..crate::chrome::Pill::new(None, "▾", false) });
        more.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "Insert volume presets"));
        let more = more.on_hover_text("Insert volume presets");
        egui::Popup::menu(&more).show(|ui| {
            crate::theme::menu(ui);
            if ui
                .add(egui::Button::selectable(match_hit, "Match hit (auto)"))
                .on_hover_text("Match each existing hit's volume when adding hitsounds (prevents extra WAV mixes)")
                .clicked()
            {
                app.set_insert_volume_match(true);
                ui.close();
            }
            ui.separator();
            for (preset, label) in PRESETS {
                if ui.add(egui::Button::selectable(!match_hit && current == preset, label)).clicked() {
                    app.set_insert_volume(preset);
                    ui.close();
                }
            }
        });
    });
}

/// Sends one press, move or release on the lanes to the editor's tools, as the Tauri canvas does.
#[expect(clippy::too_many_arguments, reason = "one argument per field of the Tauri Pointer action it mirrors")]
pub fn pointer(
    app: &mut Application,
    phase: PointerPhase,
    ms: f64,
    row: i32,
    (x, y): (f64, f64),
    right: bool,
    clicks: u32,
    modifiers: egui::Modifiers,
    (visible_rows, volume_lanes): (&[usize], &[usize]),
    value: Option<f64>,
) {
    let input = PointerInput {
        time: SongTime::from_ms(ms.max(0.0)),
        row,
        row_value: value,
        surface: if value.is_some() { PointerSurface::ValueLane } else { PointerSurface::Grid },
        button: if right { PointerButton::Right } else { PointerButton::Left },
        mods: crate::input::mods(modifiers),
        click_count: clicks,
        x,
        y,
    };
    app.pointer_in_view(phase, input, Some(volume_lanes).filter(|l| !l.is_empty()), Some(visible_rows));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::tests::opened;
    use dawsu_test_support::Scratch;

    /// The ▾ tooltip names no key: tapping 4 picks Erase, not the overflow menu.
    #[test]
    fn the_more_tools_tooltip_names_no_key() {
        assert_eq!(more_tools_tip(None), "More tools");
        assert_eq!(more_tools_tip(Some("Ramp")), "Ramp, More tools");
    }

    fn hits_on(app: &Application, row: usize) -> Vec<f64> {
        crate::timeline::lanes(app).rows.into_iter().find(|r| r.scene_row == row).map(|r| r.hits_ms).unwrap_or_default()
    }

    /// The pointer reaches the editor's own tools: Draw places a hit where the lane is pressed, on
    /// the snap grid, and Erase takes it away again.
    /// The Ramp tool in the volume lane ramps every hit between the press and the release.
    #[test]
    fn a_ramp_in_the_volume_lane_ramps_the_hits_between() {
        let (_scratch, mut app) = opened("native-ramp", "256,192,1000,1,0,0:0:0:0:\n256,192,1500,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n");
        app.set_tool(ToolKind::Ramp);
        let none = egui::Modifiers::NONE;
        let rows = [crate::timeline::lanes(&app).rows[0].scene_row];
        pointer(&mut app, PointerPhase::Down, 1000.0, -1, (0.0, 0.0), false, 1, none, (&rows, &[]), Some(100.0));
        pointer(&mut app, PointerPhase::Move, 2000.0, -1, (0.0, 0.0), false, 1, none, (&rows, &[]), Some(20.0));
        pointer(&mut app, PointerPhase::Up, 2000.0, -1, (0.0, 0.0), false, 1, none, (&rows, &[]), Some(20.0));
        assert_eq!(crate::timeline::lanes(&app).rows[0].volumes, [Some(100), Some(60), Some(20)]);
    }

    /// Select + right-click on a hit erases it (Tauri; user decision 2026-12-01), as the native
    /// timeline sends it: the press carries the right button, the release does not.
    #[test]
    fn select_right_click_on_a_hit_erases_it() {
        let (_scratch, mut app) = opened("native-select-right", "256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n");
        let row = crate::timeline::lanes(&app).rows[0].scene_row;
        app.set_tool(ToolKind::Select);
        let none = egui::Modifiers::NONE;
        pointer(&mut app, PointerPhase::Down, 1000.0, row as i32, (0.0, 0.0), true, 1, none, (&[row], &[]), None);
        pointer(&mut app, PointerPhase::Up, 1000.0, row as i32, (0.0, 0.0), false, 1, none, (&[row], &[]), None);
        assert_eq!(hits_on(&app, row), [2000.0], "exact time");
    }

    #[test]
    fn the_pills_are_every_tool_with_the_keymaps_keys() {
        let scratch = Scratch::new("native-pills");
        let app = Application::with_data_root(scratch.path("data"));
        let names: Vec<&str> = pills().iter().map(|(_, name)| *name).collect();
        assert_eq!(names, ["Select", "Grab", "Range", "Draw", "Erase", "Mute", "Ramp"]);
        let draw = app.shortcuts().into_iter().find(|(id, _, _)| *id == ToolKind::Draw.command().id).unwrap();
        assert_eq!(draw.2.first().map(String::as_str), Some("2"), "the DAW preset's Draw key");
    }

    #[test]
    fn draw_places_a_snapped_hit_and_erase_removes_it() {
        let (_scratch, mut app) = opened("native-tools", "256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n");
        let row = crate::timeline::lanes(&app).rows[0].scene_row;
        assert_eq!(hits_on(&app, row), [1000.0, 2000.0]);
        app.set_snap_options(true, 1, 4, SnapMode::Grid);
        app.set_tool(ToolKind::Draw);
        let none = egui::Modifiers::NONE;
        // 1490 ms snaps to the 1/4 grid line at 1500 ms (125 ms steps at 120 BPM).
        pointer(&mut app, PointerPhase::Down, 1490.0, row as i32, (0.0, 0.0), false, 1, none, (&[row], &[]), None);
        pointer(&mut app, PointerPhase::Up, 1490.0, row as i32, (0.0, 0.0), false, 1, none, (&[row], &[]), None);
        assert_eq!(hits_on(&app, row), [1000.0, 1500.0, 2000.0]);
        app.set_tool(ToolKind::Erase);
        pointer(&mut app, PointerPhase::Down, 1500.0, row as i32, (0.0, 0.0), false, 1, none, (&[row], &[]), None);
        pointer(&mut app, PointerPhase::Up, 1500.0, row as i32, (0.0, 0.0), false, 1, none, (&[row], &[]), None);
        assert_eq!(hits_on(&app, row), [1000.0, 2000.0]);

        // The volume lane: a click sets the moment's volume (MomentVolume), and Undo restores it.
        assert!(app.set_moment_volume_at_scoped(2000.0, 40, None));
        let volume_at_2000 = |app: &Application| crate::timeline::lanes(app).rows[0].volumes[1];
        assert_eq!(volume_at_2000(&app), Some(40));
        app.command("undo");
        assert_eq!(volume_at_2000(&app), Some(100));
    }
}
