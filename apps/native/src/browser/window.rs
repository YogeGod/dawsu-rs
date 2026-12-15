//! The sample browser in its own OS window (an egui viewport), which can go to a second screen:
//! places and the folder tree on the left; Pack, Role, Slot and Tags filter columns, the list and a
//! large preview on the right. The docked Media tab keeps its full browser alongside it so the user
//! can browse or drag samples onto lanes from the main window as well.

use super::{Browser, actions, facets_ui, state, tree_ui};
use dawsu_application::{Application, view::SceneSnapshot};
use eframe::egui::{self, CornerRadius, RichText, Sense, Stroke};
use std::path::Path;

pub(crate) const WINDOW_SIZE: [f32; 2] = [1180.0, 760.0];
const LEFT_W: f32 = 236.0;
const FILTER_H: f32 = 176.0;

/// Shows the window while it is open; its close button docks the browser again.
pub(crate) fn show_viewport(ctx: &egui::Context, app: &mut Application, scene: Option<&SceneSnapshot>, state: &mut Browser) {
    // Runs every frame, so staged imports land whether or not any browser view shows.
    super::imports::poll(ctx, app, state);
    super::entry_ui::handle_shortcut(ctx, app, state);
    if !state.window_open {
        return;
    }
    let mut builder = egui::ViewportBuilder::default().with_title("Sample browser").with_inner_size(WINDOW_SIZE).with_min_inner_size([760.0, 480.0]);
    if let Some(icon) = crate::chrome::window_icon() {
        builder = builder.with_icon(icon);
    }
    let closed = ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("sample-browser"), builder, |ui, _| {
        egui::Frame::new().fill(crate::theme::palette().panel).inner_margin(10).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            show_wide(ui, app, scene, state);
        });
        ui.ctx().input(|i| i.viewport().close_requested())
    });
    if closed {
        state.window_open = false;
        state.window_row_focused = false;
    }
}

/// The window's body (also drawn directly by the headless tests).
pub fn show_wide(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, state: &mut Browser) {
    ui.push_id("browser-wide", |ui| {
        let p = crate::theme::palette();
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        let prev_stamp = state.last_mapset_stamp.clone();
        let place = state::refresh(ui.ctx(), app, scene, state);
        if prev_stamp != state.last_mapset_stamp || !matches!(state.location, dawsu_application::media_pool::MediaLocation::Mapset) {
            state.confirm_delete_mapset = None;
        }
        state.root_key = place.root_key.clone();
        let data_root = app.data_root().to_path_buf();
        let (pool, fingerprints) = (state.services.pool(&data_root), state.services.fingerprints(&data_root));

        // Top strip: place, refresh and the file-property filters; where the list starts; Dock.
        ui.horizontal(|ui| {
            ui.allocate_ui(egui::vec2((ui.available_width() - 130.0).max(300.0), 26.0), |ui| {
                crate::browser_filters::show_top_bar(ui, app, state, &pool, &fingerprints)
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let dock = ui.add(egui::Button::new(RichText::new("⇤ Dock").size(11.5)).min_size(egui::vec2(0.0, 24.0)));
                if dock.on_hover_text("Put the sample browser back in the side panel").clicked() {
                    state.window_open = false;
                    state.window_row_focused = false;
                }
            });
        });
        let ctrl_f = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F));

        // Two fixed columns from explicit rects, so wide content never pushes the right side out.
        let body = ui.available_rect_before_wrap();
        let left = egui::Rect::from_min_size(body.min, egui::vec2(LEFT_W, body.height()));
        let right = egui::Rect::from_min_max(egui::pos2(left.right() + 8.0, body.top()), body.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(left).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
            egui::Frame::new()
                .fill(p.chrome)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(CornerRadius::same(crate::theme::RADIUS_PANEL))
                .inner_margin(egui::Margin::same(6))
                .show(ui, |ui| {
                    ui.set_min_size(egui::vec2(LEFT_W - 14.0, body.height() - 14.0));
                    ui.set_max_width(LEFT_W - 14.0);
                    ui.label(RichText::new("FOLDERS").font(crate::theme::semibold(10.5)).color(p.muted));
                    let root_name = place.root.as_deref().and_then(Path::file_name).and_then(|n| n.to_str()).unwrap_or("Place").to_string();
                    if let Some(tree) = state.source.as_ref().map(|s| std::sync::Arc::clone(&s.tree)) {
                        egui::ScrollArea::vertical().id_salt("browser-tree").max_height(body.height() - 70.0).auto_shrink([false, false]).show(ui, |ui| {
                            let current = state.query.folder.clone();
                            if let Some(picked) = tree_ui::show(ui, &tree, &root_name, current.as_deref(), &mut state.tree_expanded) {
                                state.query.folder = picked;
                            }
                        });
                    }
                    ui.checkbox(&mut state.query.folder_only, "This folder only");
                });
        });
        ui.scope_builder(egui::UiBuilder::new().max_rect(right).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
            ui.set_max_width(right.width());
            crate::browser_filters::show_search_bar(ui, &mut state.query.search, ctrl_f);
            if state.filters_open {
                crate::browser_filters::show(ui, &mut state.query);
            }
            let mut import_pack = false;
            if let (Some(source), Some(cache)) = (state.source.as_ref(), state.query_cache.as_ref()) {
                let tag_names = state.services.tags.as_ref().map(|t| t.tag_names()).unwrap_or_default();
                let view = facets_ui::FacetView { facets: &source.facets, counts: &cache.result.counts, tag_names: &tag_names };
                facets_ui::filter_columns(ui, &mut state.filters, &view, FILTER_H);
                facets_ui::active_row(ui, &mut state.filters, &source.facets, cache.result.rows.len(), cache.result.total_indexed);
                import_pack = facets_ui::pack_import_strip(
                    ui,
                    facets_ui::PackImportState {
                        pack_active: !state.filters.packs.is_empty(),
                        folder_active: state.query.folder.is_some(),
                        shown: cache.result.rows.len(),
                        has_map: app.document().is_some(),
                        busy: app.is_busy(),
                    },
                    &mut state.auto_fit_pack,
                );
            }
            if import_pack {
                actions::import_visible_pack(app, state);
            }
            let confirm_reserve = if state.confirm_delete_mapset.is_some() { 56.0 } else { 0.0 };
            let budget = (ui.available_height() - 214.0 - confirm_reserve).max(120.0);
            if let Some(ev) = super::list(ui, app, state, &place, budget, true) {
                actions::handle_table_event(app, scene, state, place.root.as_deref(), &place.root_key, ev);
            }
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                super::preview(ui, app, scene, state, 72.0);
                super::show_delete_confirm_bar(ui, app, state);
            });
        });
        ui.allocate_rect(body, Sense::hover());
    });
}

/// Compact strip in the docked Media tab while the full browser window is also open, giving a
/// one-click Bring back control without replacing the docked list.
pub(crate) fn show_popout_strip(ui: &mut egui::Ui, state: &mut Browser) {
    let p = crate::theme::palette();
    egui::Frame::new()
        .fill(p.chrome)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
        .inner_margin(egui::Margin::symmetric(6, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Sample browser open").size(11.0).color(p.muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let bring_back = ui.add(egui::Button::new(RichText::new("⇤ Bring back").size(11.0)).min_size(egui::vec2(0.0, 20.0)));
                    if bring_back.on_hover_text("Close the sample browser window").clicked() {
                        state.window_open = false;
                        state.window_row_focused = false;
                    }
                });
            });
        });
}
