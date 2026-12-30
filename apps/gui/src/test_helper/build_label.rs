//! Display-only build identity. Profile reset and the checklist still use the original build ID.
use eframe::egui;
use std::sync::LazyLock;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const NUMBER: Option<&str> = option_env!("DAWSU_TEST_BUILD_NUMBER");

fn format_title(commit: &str, stamp: &str, number: Option<&str>) -> String {
    let suffix = number.map_or_else(String::new, |n| format!(" #{n}"));
    let revision = if commit == "unknown" { "local" } else { commit };
    format!("dawsu! TEST{suffix} · {stamp} · {revision} · v{VERSION}")
}

/// Initialized once at plugin setup, before the first frame. A packaged build keeps its
/// embedded time across copies. Direct Cargo builds can only report the file's timestamp.
pub(super) fn title() -> &'static str {
    static TITLE: LazyLock<String> = LazyLock::new(|| {
        let stamp = option_env!("DAWSU_TEST_BUILD_TIME").filter(|s| !s.is_empty());
        if let Some(time) = stamp {
            return format_title(super::build_id(), time, NUMBER);
        }
        let modified = std::env::current_exe().and_then(|path| path.metadata()).and_then(|meta| meta.modified());
        let file_time = match modified {
            Ok(time) => format!("File {}", crate::crash::format_utc_timestamp(time).replace('T', " ").replace('Z', " UTC")),
            Err(_) => "Build time unavailable".to_owned(),
        };
        format_title(super::build_id(), &file_time, NUMBER)
    });
    &TITLE
}

pub(super) fn show(ui: &mut egui::Ui, color: egui::Color32) {
    static LABEL: LazyLock<String> = LazyLock::new(|| match NUMBER {
        Some(number) => format!("#{number}"),
        None if super::build_id() == "unknown" => VERSION.into(),
        None => super::build_id().into(),
    });
    let label = LABEL.as_str();
    let build = ui.add(egui::Label::new(egui::RichText::new(label).small().color(color)).sense(egui::Sense::click()));
    ui.ctx().accesskit_node_builder(build.id, |node| {
        node.set_role(egui::accesskit::Role::Button);
        node.set_label(format!("Copy build details for {label}"));
    });
    if build.clicked() {
        ui.ctx().copy_text(title().to_owned());
    }
    build.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_ui(|ui| {
        ui.label(title());
        ui.label("Click to copy build details");
        if let Some(status) = super::profile::hover_text() {
            ui.label(status);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rebuilds_with_the_same_dirty_commit_have_distinct_titles() {
        let stamp = "2026-12-20 12:01:03 +01:00";
        let first = format_title("0123abcd-dirty", stamp, Some("25"));
        let next = format_title("0123abcd-dirty", stamp, Some("26"));
        assert_ne!(first, next);
        assert_eq!(next, format!("dawsu! TEST #26 · {stamp} · 0123abcd-dirty · v{VERSION}"));
        let local = format_title("unknown", "File 2026-12-20 11:01:03 UTC", None);
        assert_eq!(local, format!("dawsu! TEST · File 2026-12-20 11:01:03 UTC · local · v{VERSION}"));
    }
}
