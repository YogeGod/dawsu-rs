//! The sample browser in its own OS window (an egui viewport), which can go to a second screen:
//! places and the folder tree on the left; Pack, Role, Slot and Tags filter columns, the list and a
//! large preview on the right. The docked Media tab shows the picked sample meanwhile, which can be
//! dragged onto a lane (a drag cannot leave its OS window).

use super::{Browser, SampleDrag, actions, facets_ui, state, tree_ui};
use crate::browser_preview::PreviewAction;
use dawsu_application::media_pool::MediaLocation;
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
    let p = crate::theme::palette();
    ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
    let place = state::refresh(ui.ctx(), app, scene, state);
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
        if let (Some(source), Some(cache)) = (state.source.as_ref(), state.query_cache.as_ref()) {
            let tag_names = state.services.tags.as_ref().map(|t| t.tag_names()).unwrap_or_default();
            let view = facets_ui::FacetView { facets: &source.facets, counts: &cache.result.counts, tag_names: &tag_names };
            facets_ui::filter_columns(ui, &mut state.filters, &view, FILTER_H);
            facets_ui::active_row(ui, &mut state.filters, &source.facets, cache.result.rows.len(), cache.result.total_indexed);
        }
        let budget = (ui.available_height() - 214.0).max(120.0);
        if let Some(ev) = super::list(ui, app, state, &place, budget, true) {
            actions::handle_table_event(app, scene, state, place.root.as_deref(), &place.root_key, ev);
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| super::preview(ui, app, scene, state, 72.0));
    });
    ui.allocate_rect(body, Sense::hover());
}

/// The docked Media tab while the browser is in its own window: the picked sample as a card to
/// drag onto a lane, with Assign, Import and Bring back.
pub(crate) fn picked_card(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, state: &mut Browser) {
    let p = crate::theme::palette();
    ui.spacing_mut().item_spacing = egui::vec2(4.0, 6.0);
    ui.add_space(8.0);
    ui.label(RichText::new("The sample browser is in its own window.").size(11.5).color(p.muted));
    let details = super::selected_details(state);
    let key = state.selected_key.clone();
    let snapshot = key.as_deref().and_then(|k| app.media_preview_snapshot().filter(|s| s.key == k));
    match (&key, &details) {
        (Some(key), Some(d)) => {
            let card = egui::Frame::new()
                .fill(p.chrome)
                .stroke(Stroke::new(1.0, p.accent))
                .corner_radius(CornerRadius::same(crate::theme::RADIUS_PANEL))
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let name = key.rsplit('/').next().unwrap_or(key);
                    ui.label(RichText::new(name).font(crate::theme::semibold(12.0)).color(p.text));
                    ui.label(RichText::new(&d.pack_line).size(10.5).color(p.muted));
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 40.0), Sense::hover());
                    ui.painter().rect_filled(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), p.panel);
                    if let Some(wave) = snapshot.as_ref().and_then(|s| s.wave.as_ref()) {
                        super::wave_paint::paint_wave(ui.painter(), rect.shrink2(egui::vec2(4.0, 3.0)), &wave.wave, super::wave_paint::role_color(d.role), 1.0);
                    }
                    ui.label(RichText::new("Drag this card onto a lane.").size(10.5).color(p.muted));
                })
                .response;
            let drag = ui.interact(card.rect, ui.scope_id().with("picked-card"), Sense::drag());
            let library = !matches!(state.location, MediaLocation::Mapset);
            let root = dawsu_application::media_pool::resolve_location_root(app, &state.location).ok();
            drag.dnd_set_drag_payload(SampleDrag { path: key.clone(), library, root: library.then_some(root).flatten() });
            if drag.dragged()
                && let Some(pos) = ui.input(|i| i.pointer.hover_pos())
            {
                super::paint_drag_chip(ui.ctx(), ui.scope_id(), pos, key.rsplit('/').next().unwrap_or(key).to_string());
            }
        }
        _ => {
            ui.label(RichText::new("Pick a sample there; it shows up here to drag onto a lane.").size(11.0).color(p.muted));
        }
    }
    ui.horizontal(|ui| {
        let has = key.is_some() && app.document().is_some();
        if ui.add_enabled(has, egui::Button::new("Assign to lane")).on_hover_text("Put the picked sample on the active lane").clicked() {
            actions::handle_preview_action(app, scene, state, PreviewAction::Select);
        }
        if ui.add_enabled(has, egui::Button::new("+ Import")).on_hover_text("Add the picked samples as new lanes").clicked() {
            actions::handle_preview_action(app, scene, state, PreviewAction::Import);
        }
        if ui.button("⇤ Bring back").on_hover_text("Put the sample browser back in the side panel").clicked() {
            state.window_open = false;
        }
    });
}
