//! The browser's filters: four columns with counts in the window (Pack, Role, Slot, Tags), a row of
//! filter menus in the docked tab, and the row of active filters with their × buttons.

use dawsu_application::browser_query::{BrowserFilters, FacetCounts, SlotIndexFilter};
use dawsu_application::media_facets::{FacetIndex, Role};
use dawsu_foundation::{Hitsound, SampleSet, Sound};
use eframe::egui::{self, CornerRadius, FontId, RichText, Sense, Stroke};
use std::collections::BTreeSet;

pub(crate) const SETS: [(SampleSet, &str); 3] = [(SampleSet::Normal, "normal"), (SampleSet::Soft, "soft"), (SampleSet::Drum, "drum")];
pub(crate) const SOUNDS: [(Hitsound, &str); 4] =
    [(Hitsound::Normal, "hitnormal"), (Hitsound::Whistle, "whistle"), (Hitsound::Finish, "finish"), (Hitsound::Clap, "clap")];

/// What the filter widgets read.
pub(crate) struct FacetView<'a> {
    pub facets: &'a FacetIndex,
    pub counts: &'a FacetCounts,
    pub tag_names: &'a BTreeSet<String>,
}

fn toggle<T: Ord + Clone>(set: &mut BTreeSet<T>, value: &T) {
    if !set.remove(value) {
        set.insert(value.clone());
    }
}

/// One selectable line with a count on the right.
fn item(ui: &mut egui::Ui, label: &str, count: usize, on: bool, color: Option<egui::Color32>) -> bool {
    let p = crate::theme::palette();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 20.0), Sense::click());
    let (fill, ink) = if on {
        (p.accent, p.accent_ink)
    } else if resp.hovered() {
        (p.hover, p.text)
    } else {
        (egui::Color32::TRANSPARENT, p.secondary)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), fill);
    let mut x = rect.left() + 6.0;
    if let Some(c) = color {
        ui.painter().circle_filled(egui::pos2(x + 3.0, rect.center().y), 3.5, c);
        x += 12.0;
    }
    let count_text = count.to_string();
    let cg = ui.painter().layout_no_wrap(count_text, FontId::monospace(10.5), if on { p.accent_ink } else { p.muted });
    let mut job = egui::text::LayoutJob::simple_singleline(label.to_string(), FontId::proportional(11.5), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width((rect.right() - x - cg.size().x - 10.0).max(20.0));
    let g = ui.fonts_mut(|f| f.layout_job(job));
    ui.painter().galley(egui::pos2(x, rect.center().y - g.size().y * 0.5), g, ink);
    ui.painter().galley(egui::pos2(rect.right() - cg.size().x - 6.0, rect.center().y - cg.size().y * 0.5), cg, ink);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, format!("{label} ({count})")));
    resp.clicked()
}

fn column(ui: &mut egui::Ui, title: &str, height: f32, body: impl FnOnce(&mut egui::Ui)) {
    let p = crate::theme::palette();
    egui::Frame::new()
        .fill(p.chrome)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(crate::theme::RADIUS_PANEL))
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            ui.set_height(height - 12.0);
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title.to_uppercase()).font(crate::theme::semibold(10.5)).color(p.muted));
            egui::ScrollArea::vertical().id_salt(("facet-col", title)).auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                body(ui);
            });
        });
}

fn role_items(ui: &mut egui::Ui, filters: &mut BrowserFilters, view: &FacetView<'_>) {
    for role in Role::ALL {
        let n = view.counts.roles.get(&role).copied().unwrap_or(0);
        let on = filters.roles.contains(&role);
        if (n > 0 || on) && item(ui, role.label(), n, on, Some(super::wave_paint::role_color(role))) {
            toggle(&mut filters.roles, &role);
        }
    }
}

fn pack_items(ui: &mut egui::Ui, filters: &mut BrowserFilters, view: &FacetView<'_>) {
    let mut order: Vec<usize> = (0..view.facets.packs.len()).collect();
    order.sort_by_cached_key(|i| view.facets.packs[*i].name.to_lowercase());
    for i in order {
        let pack = &view.facets.packs[i];
        let n = view.counts.packs.get(i).copied().unwrap_or(0);
        let on = filters.packs.contains(&pack.folder);
        if n == 0 && !on {
            continue;
        }
        if item(ui, &pack.name, n, on, None) {
            toggle(&mut filters.packs, &pack.folder);
        }
    }
}

fn tag_items(ui: &mut egui::Ui, filters: &mut BrowserFilters, view: &FacetView<'_>) {
    if item(ui, "★ Favorites", view.counts.favorites, filters.favorites_only, None) {
        filters.favorites_only = !filters.favorites_only;
    }
    for name in view.tag_names {
        let n = view.counts.user_tags.get(name).copied().unwrap_or(0);
        if item(ui, name, n, filters.user_tags.contains(name), Some(tag_color(name))) {
            toggle(&mut filters.user_tags, name);
        }
    }
}

/// A tag's dot color, the same every run.
pub(crate) fn tag_color(name: &str) -> egui::Color32 {
    let hash = name.bytes().fold(0x811c_9dc5_u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
    let p = crate::theme::palette();
    [p.kick, p.hat, p.percussion, p.clap, p.teal][hash as usize % 5]
}

/// The slot grid: sample set rows × hitsound columns, plus the custom index row.
fn slot_grid(ui: &mut egui::Ui, filters: &mut BrowserFilters, view: &FacetView<'_>) {
    let p = crate::theme::palette();
    let label_w = 46.0;
    let cell_w = ((ui.available_width() - label_w - 8.0) / 4.0).floor().max(26.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.add_sized([label_w, 14.0], egui::Label::new(""));
        for (_, name) in SOUNDS {
            ui.add_sized([cell_w, 14.0], egui::Label::new(RichText::new(name).size(10.0).color(p.muted)));
        }
    });
    for (set, set_name) in SETS {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.add_sized([label_w, 18.0], egui::Label::new(RichText::new(set_name).size(10.5).color(p.muted)));
            for (hit, hit_name) in SOUNDS {
                let cell_key = (set, Sound::Hit(hit));
                let n = view.counts.slots.get(&cell_key).copied().unwrap_or(0);
                let on = filters.slots.contains(&cell_key);
                let name = format!("{set_name}-{}", if hit_name == "hitnormal" { "hitnormal".to_string() } else { format!("hit{hit_name}") });
                let resp = cell(ui, &n.to_string(), cell_w, on, n == 0, None);
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &name));
                if resp.on_hover_text(name).clicked() {
                    toggle(&mut filters.slots, &cell_key);
                }
            }
        });
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.add_sized([label_w, 18.0], egui::Label::new(RichText::new("index").size(10.5).color(p.muted)));
        for idx in SlotIndexFilter::ALL {
            let n = view.counts.slot_index.get(&idx).copied().unwrap_or(0);
            let text = if idx == SlotIndexFilter::Any { "any".to_string() } else { format!("{} · {n}", idx.label()) };
            if cell(ui, &text, cell_w, filters.slot_index == idx, n == 0 && idx != SlotIndexFilter::Any, None).clicked() {
                filters.slot_index = idx;
            }
        }
    });
}

pub(crate) fn chip(ui: &mut egui::Ui, text: &str, on: bool) -> egui::Response {
    let p = crate::theme::palette();
    let (fill, ink, stroke) = if on { (p.accent, p.accent_ink, Stroke::new(1.0, p.accent)) } else { (p.control, p.secondary, Stroke::new(1.0, p.border)) };
    ui.add(
        egui::Button::new(RichText::new(text).size(10.5).color(ink))
            .fill(fill)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
            .min_size(egui::vec2(0.0, 18.0)),
    )
}

/// The window's four filter columns.
pub(crate) fn filter_columns(ui: &mut egui::Ui, filters: &mut BrowserFilters, view: &FacetView<'_>, height: f32) {
    let w = ui.available_width();
    let gap = 8.0;
    let widths = [(w - 3.0 * gap) * 0.3, (w - 3.0 * gap) * 0.18, (w - 3.0 * gap) * 0.32, (w - 3.0 * gap) * 0.2];
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.allocate_ui_with_layout(egui::vec2(widths[0], height), egui::Layout::top_down(egui::Align::Min), |ui| {
            column(ui, "Pack", height, |ui| pack_items(ui, filters, view))
        });
        ui.allocate_ui_with_layout(egui::vec2(widths[1], height), egui::Layout::top_down(egui::Align::Min), |ui| {
            column(ui, "Role", height, |ui| role_items(ui, filters, view))
        });
        ui.allocate_ui_with_layout(egui::vec2(widths[2], height), egui::Layout::top_down(egui::Align::Min), |ui| {
            column(ui, "Slot (sample set × sound)", height, |ui| slot_grid(ui, filters, view))
        });
        ui.allocate_ui_with_layout(egui::vec2(widths[3], height), egui::Layout::top_down(egui::Align::Min), |ui| {
            column(ui, "Tags", height, |ui| tag_items(ui, filters, view))
        });
    });
}

/// One equal-size grid cell: `width` wide, 22 px high, an optional role-color dot.
pub(crate) fn cell(ui: &mut egui::Ui, text: &str, width: f32, on: bool, dim: bool, dot: Option<egui::Color32>) -> egui::Response {
    let p = crate::theme::palette();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 22.0), Sense::click());
    let (fill, ink) = if on {
        (p.accent, p.accent_ink)
    } else if resp.hovered() {
        (p.hover, p.text)
    } else {
        (p.control, if dim { p.disabled } else { p.secondary })
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(crate::theme::RADIUS_SMALL),
        fill,
        Stroke::new(1.0, if on { p.accent } else { p.border }),
        egui::StrokeKind::Inside,
    );
    let mut x = rect.left() + 6.0;
    if let Some(c) = dot {
        ui.painter().circle_filled(egui::pos2(x + 3.0, rect.center().y), 3.5, c);
        x += 11.0;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), FontId::proportional(11.0), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width((rect.right() - x - 4.0).max(12.0));
    let g = ui.fonts_mut(|f| f.layout_job(job));
    let gx = if dot.is_some() { x } else { rect.center().x - g.size().x * 0.5 };
    ui.painter().galley(egui::pos2(gx, rect.center().y - g.size().y * 0.5), g, ink);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, text));
    resp
}

/// Lays `count` equal cells out in rows of `cols`; `draw(ui, index, width)` draws one.
fn grid(ui: &mut egui::Ui, cols: usize, count: usize, mut draw: impl FnMut(&mut egui::Ui, usize, f32)) {
    let gap = 3.0;
    let width = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32).floor();
    for row in 0..count.div_ceil(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for i in row * cols..((row + 1) * cols).min(count) {
                draw(ui, i, width);
            }
        });
    }
}

/// Which filter the docked tab shows under its filter tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum DockedFilter {
    #[default]
    None,
    Role,
    Slot,
    Pack,
    Tags,
}

/// The docked tab's filters: four equal tabs (Role, Slot, Pack, Tags) and, under the open one, its
/// values as a grid of equal buttons (the same filters as the window's columns).
pub(crate) fn docked_filters(ui: &mut egui::Ui, filters: &mut BrowserFilters, view: &FacetView<'_>, open: &mut DockedFilter) {
    let slot_n = filters.slots.len() + usize::from(filters.slot_index != SlotIndexFilter::Any);
    let tabs = [
        (DockedFilter::Role, "Role", filters.roles.len()),
        (DockedFilter::Slot, "Slot", slot_n),
        (DockedFilter::Pack, "Pack", filters.packs.len()),
        (DockedFilter::Tags, "Tags", filters.user_tags.len() + usize::from(filters.favorites_only)),
    ];
    grid(ui, 4, tabs.len(), |ui, i, w| {
        let (tab, name, n) = tabs[i];
        let text = if n == 0 { name.to_string() } else { format!("{name} · {n}") };
        let resp = cell(ui, &text, w, *open == tab, false, None);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, *open == tab, format!("{name} filter")));
        if resp.on_hover_text(format!("Filter by {}", name.to_lowercase())).clicked() {
            *open = if *open == tab { DockedFilter::None } else { tab };
        }
    });
    match *open {
        DockedFilter::None => {}
        DockedFilter::Role => {
            let roles: Vec<Role> = Role::ALL.into_iter().filter(|r| view.counts.roles.get(r).copied().unwrap_or(0) > 0 || filters.roles.contains(r)).collect();
            grid(ui, 2, roles.len(), |ui, i, w| {
                let role = roles[i];
                let n = view.counts.roles.get(&role).copied().unwrap_or(0);
                let on = filters.roles.contains(&role);
                if cell(ui, &format!("{} ({n})", role.label()), w, on, n == 0, Some(super::wave_paint::role_color(role))).clicked() {
                    toggle(&mut filters.roles, &role);
                }
            });
        }
        DockedFilter::Slot => slot_grid(ui, filters, view),
        DockedFilter::Pack => {
            egui::ScrollArea::vertical().id_salt("docked-packs").max_height(5.0 * 25.0).show(ui, |ui| {
                let mut order: Vec<usize> = (0..view.facets.packs.len())
                    .filter(|i| view.counts.packs.get(*i).copied().unwrap_or(0) > 0 || filters.packs.contains(&view.facets.packs[*i].folder))
                    .collect();
                order.sort_by_cached_key(|i| view.facets.packs[*i].name.to_lowercase());
                grid(ui, 1, order.len(), |ui, i, w| {
                    let pack = &view.facets.packs[order[i]];
                    let n = view.counts.packs.get(order[i]).copied().unwrap_or(0);
                    if cell(ui, &format!("{} ({n})", pack.name), w, filters.packs.contains(&pack.folder), n == 0, None).clicked() {
                        toggle(&mut filters.packs, &pack.folder);
                    }
                });
            });
        }
        DockedFilter::Tags => {
            let names: Vec<&String> = view.tag_names.iter().collect();
            grid(ui, 2, names.len() + 1, |ui, i, w| {
                if i == 0 {
                    if cell(ui, &format!("★ Favorites ({})", view.counts.favorites), w, filters.favorites_only, view.counts.favorites == 0, None).clicked() {
                        filters.favorites_only = !filters.favorites_only;
                    }
                    return;
                }
                let name = names[i - 1];
                let n = view.counts.user_tags.get(name).copied().unwrap_or(0);
                if cell(ui, &format!("{name} ({n})"), w, filters.user_tags.contains(name), n == 0, Some(tag_color(name))).clicked() {
                    toggle(&mut filters.user_tags, name);
                }
            });
        }
    }
}

/// Takes one filter off (the × of its chip).
type RemoveFilter = Box<dyn FnOnce(&mut BrowserFilters)>;

/// The active filters as chips with ×, the result count, and Clear all.
pub(crate) fn active_row(ui: &mut egui::Ui, filters: &mut BrowserFilters, facets: &FacetIndex, shown: usize, total: usize) {
    let p = crate::theme::palette();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        let mut remove: Option<RemoveFilter> = None;
        for folder in filters.packs.clone() {
            let name = facets.packs.iter().find(|p| p.folder == folder).map_or(folder.clone(), |p| p.name.clone());
            if chip(ui, &format!("{name} ×"), true).on_hover_text("Remove this filter").clicked() {
                remove = Some(Box::new(move |f| {
                    f.packs.remove(&folder);
                }));
            }
        }
        for role in filters.roles.clone() {
            if chip(ui, &format!("{} ×", role.label()), true).clicked() {
                remove = Some(Box::new(move |f| {
                    f.roles.remove(&role);
                }));
            }
        }
        for cell in filters.slots.clone() {
            let set = SETS.iter().find(|s| s.0 == cell.0).map_or("", |s| s.1);
            // The slot's file name, as the grid names it: `soft-hitclap`.
            let hit = match cell.1 {
                Sound::Hit(h) => SOUNDS.iter().find(|s| s.0 == h).map_or("", |s| s.1.trim_start_matches("hit")),
                Sound::Slider(_) => "slider",
            };
            let name = if matches!(cell.1, Sound::Hit(_)) { format!("{set}-hit{hit}") } else { format!("{set}-{hit}") };
            if chip(ui, &format!("{name} ×"), true).clicked() {
                remove = Some(Box::new(move |f| {
                    f.slots.remove(&cell);
                }));
            }
        }
        if filters.slot_index != SlotIndexFilter::Any && chip(ui, &format!("Index {} ×", filters.slot_index.label()), true).clicked() {
            remove = Some(Box::new(|f| f.slot_index = SlotIndexFilter::Any));
        }
        for tag in filters.user_tags.clone() {
            if chip(ui, &format!("{tag} ×"), true).clicked() {
                remove = Some(Box::new(move |f| {
                    f.user_tags.remove(&tag);
                }));
            }
        }
        if filters.favorites_only && chip(ui, "★ Favorites ×", true).clicked() {
            remove = Some(Box::new(|f| f.favorites_only = false));
        }
        if let Some(remove) = remove {
            remove(filters);
        }
        ui.label(RichText::new(format!("{shown} of {total} samples")).size(11.0).color(p.muted));
        if filters.active_count() > 0 && ui.add(egui::Button::new(RichText::new("Clear all").size(11.0)).min_size(egui::vec2(0.0, 20.0))).clicked() {
            filters.clear();
        }
    });
}

pub(crate) const AUTO_FIT_TOOLTIP: &str = "Optional: match samples by osu! hitsound slot (e.g. drum-hitnormal, soft-hitclap2) to replace existing map lanes in place in one Undo step; unmatched samples are added as new lanes.";

pub(crate) struct PackImportState {
    pub pack_active: bool,
    pub folder_active: bool,
    pub shown: usize,
    pub has_map: bool,
    pub busy: bool,
}

/// Compact whole-pack or folder import strip shown below the active filter row when a pack or
/// folder filter is active and 1..=128 rows are visible with an open map. Returns `true` when the
/// primary import button is clicked.
pub(crate) fn pack_import_strip(ui: &mut egui::Ui, info: PackImportState, auto_fit_pack: &mut bool) -> bool {
    if !info.has_map || !(info.pack_active || info.folder_active) || !(1..=128).contains(&info.shown) {
        return false;
    }
    let p = crate::theme::palette();
    let mut clicked = false;
    let scope = if info.pack_active { "pack" } else { "folder" };
    let shown = info.shown;
    let label = format!("+ Import {scope} ({shown})");
    let tip = if *auto_fit_pack {
        format!("Auto-fit all {shown} shown {scope} samples into matching osu! slots in one Undo step (unmatched samples are added as new lanes)")
    } else {
        format!("Import all {shown} shown {scope} samples as new timeline lanes in one Undo step")
    };
    egui::Frame::new()
        .fill(p.chrome)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
        .inner_margin(egui::Margin::symmetric(6, 4))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 4.0);
                let enabled = !info.busy;
                let fill = if enabled { p.accent } else { p.control };
                let ink = if enabled { p.accent_ink } else { p.disabled };
                let btn = ui
                    .add_enabled(
                        enabled,
                        egui::Button::new(RichText::new(label).size(11.0).color(ink))
                            .fill(fill)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
                            .min_size(egui::vec2(0.0, 22.0)),
                    )
                    .on_hover_text(&tip)
                    .on_disabled_hover_text("Wait for the current task to finish");
                if btn.clicked() {
                    clicked = true;
                }
                ui.checkbox(auto_fit_pack, RichText::new("Auto-fit to current map").size(11.0).color(p.text)).on_hover_text(AUTO_FIT_TOOLTIP);
            });
        });
    clicked
}
