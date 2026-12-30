//! The headings of the song list, the group titles, and what it says in place of songs.

use super::filters::{grouped_label, skipped_keywords_note, songs_count_label};
use super::lines::{Block, Message, Section};
use super::list::{Act, Cx};
use super::songs_empty;
use crate::overview_screen::button::Button;
use crate::theme::{self, Palette};
use dawsu_application::songs_filter::GroupMode;
use eframe::egui::{self, Align2, FontId, Rect, Sense, Stroke, pos2, vec2};

pub(super) fn heading(ui: &mut egui::Ui, rect: Rect, section: Section, cx: &Cx<'_>, first: bool, p: &Palette) -> Option<Act> {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, p.panel);
    let text = match section {
        Section::Recent => "Recent",
        Section::Found => "Songs folder",
    };
    let label = painter.text(pos2(rect.left() + 16.0, rect.center().y), Align2::LEFT_CENTER, text, theme::semibold(13.0), p.secondary);
    // The painted text has no name of its own for screen readers.
    ui.interact(label, egui::Id::unique(("song-heading", text)), Sense::hover()).widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    let mut act = None;
    if first && cx.undo_revert {
        let button = Button { height: 22.0, enabled: !cx.busy, ..Button::new("Undo revert") };
        let at = pos2(label.right() + 14.0, rect.center().y - 11.0);
        act = button.show(ui, egui::Id::unique("undo-revert"), at, p).clicked().then_some(Act::UndoRevert);
    }
    let result = cx.library.result.as_ref();
    let skipped = result.map(|list| skipped_keywords_note(&list.skipped)).filter(|note| section == Section::Found && !note.is_empty());
    let right = pos2(rect.right() - 16.0, rect.center().y);
    if let Some(note) = skipped {
        painter.text(right, Align2::RIGHT_CENTER, note, FontId::proportional(12.0), crate::schemes::text_on(p.warning, p.panel));
    } else if first {
        let text = match result {
            _ if cx.library.is_refreshing() => "Reading the Songs folder…".to_string(),
            None => return act,
            Some(list) => {
                let total = list.index().mapsets.len();
                let only_offline = cx.filters.query.trim().is_empty() && cx.filters.names().is_empty() && cx.filters.group == GroupMode::None;
                if only_offline { songs_count_label(total, list.len(), cx.filters.hide_offline) } else { found_label(list, total) }
            }
        };
        painter.text(right, Align2::RIGHT_CENTER, text, FontId::proportional(12.0), p.muted);
    }
    act
}

fn found_label(list: &dawsu_application::songs_list::SongsList, total: usize) -> String {
    let found = if list.groups.is_empty() { list.len() } else { list.groups.iter().map(|g| g.count).sum() };
    format!("{} of {}", super::grouped(found.min(total)), grouped_label(total))
}

pub(super) fn group(ui: &egui::Ui, rect: Rect, at: usize, cx: &Cx<'_>, p: &Palette) -> Option<Act> {
    let list = cx.library.result.as_ref()?;
    let group = list.groups.get(at)?;
    let open = list.open_group.as_ref() == Some(&group.title);
    let response = ui.interact(rect, egui::Id::unique(("song-group", &group.title)), if cx.busy { Sense::hover() } else { Sense::CLICK });
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, !cx.busy, open, format!("Group: {}", group.title)));
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, if response.hovered() && !cx.busy { p.hover } else { p.panel });
    painter.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, p.canvas));
    crate::chrome::draw(ui, if open { "ChevronDown" } else { "ChevronRight" }, pos2(rect.left() + 22.0, rect.center().y), 13.0, p.secondary);
    painter.text(pos2(rect.left() + 36.0, rect.center().y), Align2::LEFT_CENTER, &group.title, theme::semibold(13.0), p.text);
    painter.text(pos2(rect.right() - 16.0, rect.center().y), Align2::RIGHT_CENTER, grouped_label(group.count), FontId::proportional(12.0), p.muted);
    response.clicked().then(|| Act::Group(group.title.clone()))
}

/// What stands in the list, from top to bottom.
pub(super) fn blocks(cx: &Cx<'_>, recent: usize) -> Vec<Block> {
    let mut blocks = Vec::new();
    if cx.recovery_error.is_some() {
        blocks.push(Block::Message(Message::RecoveryError));
    }
    if recent == 0 && cx.songs_folder.is_none() {
        blocks.push(Block::Message(Message::Welcome));
        return blocks;
    }
    if recent > 0 {
        blocks.extend([Block::Heading(Section::Recent), Block::Songs { section: Section::Recent, count: recent }]);
    }
    blocks.push(Block::Heading(Section::Found));
    let message = |message| [Block::Message(message)];
    match &cx.library.result {
        _ if cx.songs_folder.is_none() => blocks.extend(message(Message::NoFolder)),
        _ if cx.library.error.is_some() => blocks.extend(message(Message::FolderError)),
        None => blocks.extend(message(Message::Reading)),
        Some(list) if list.is_empty() && list.groups.is_empty() => blocks.extend(message(Message::Nothing)),
        Some(list) if list.groups.is_empty() => blocks.push(Block::Songs { section: Section::Found, count: list.len() }),
        Some(list) => {
            for (i, group) in list.groups.iter().enumerate() {
                blocks.push(Block::Group(i));
                if list.open_group.as_ref() == Some(&group.title) {
                    blocks.push(Block::Songs { section: Section::Found, count: list.len() });
                }
            }
        }
    }
    blocks
}

pub(super) fn say(ui: &mut egui::Ui, rect: Rect, message: Message, cx: &Cx<'_>, p: &Palette) -> Option<Act> {
    let area = rect.shrink2(vec2(16.0, if message == Message::Welcome { 0.0 } else { 12.0 }));
    let mut ui = ui.new_child(egui::UiBuilder::new().id_salt(("song-list-message", message as u8)).max_rect(area));
    ui.spacing_mut().item_spacing.y = 8.0;
    let choose = |yes: bool| yes.then_some(Act::ChooseFolder);
    match message {
        Message::Welcome => {
            let undo = cx.undo_revert && ui.put(Rect::from_min_size(area.min, vec2(110.0, 28.0)), egui::Button::new("Undo revert")).clicked();
            choose(songs_empty::welcome(&mut ui, cx.busy)).or(undo.then_some(Act::UndoRevert))
        }
        Message::NoFolder => choose(songs_empty::no_folder(&mut ui, cx.busy)),
        Message::FolderError => choose(songs_empty::folder_error(&mut ui, cx.songs_folder?, cx.library.error.as_deref()?, cx.busy)),
        Message::Reading => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(egui::RichText::new("Reading the Songs folder…").color(p.muted));
            });
            None
        }
        Message::Nothing => {
            let needs_osu_db = cx.library.result.as_ref().is_some_and(|list| list.needs_osu_db);
            songs_empty::show(&mut ui, cx.filters, cx.busy, needs_osu_db).then_some(Act::ClearFilters)
        }
        Message::RecoveryError => {
            ui.label(egui::RichText::new(format!("Unsaved copies could not be read: {}", cx.recovery_error?)).color(p.error));
            None
        }
    }
}
