use super::{CountTone, FileDiffKind, draw_count_dot, target_count_items, target_coverage_pct};
use dawsu_application::output::{HitCounts, TargetCounts};
use eframe::egui::{self, RichText, vec2};

#[derive(Debug, PartialEq)]
enum Badge {
    Failed,
    Verified,
    Neutral,
}

fn badge(matched: usize, changed: usize, passed: Option<bool>) -> Badge {
    match passed {
        Some(false) => Badge::Failed,
        Some(true) if matched != 0 || changed != 0 => Badge::Verified,
        _ => Badge::Neutral,
    }
}

pub(super) fn failed(ui: &mut egui::Ui) {
    ui.label(RichText::new("✕ Check failed").size(11.5).color(crate::theme::palette().error));
}

pub(super) fn draw(ui: &mut egui::Ui, cnt: &TargetCounts, hits: HitCounts, diff: Option<FileDiffKind>, passed: Option<bool>) {
    let p = crate::theme::palette();
    let empty = cnt.matched == 0 && cnt.changed == 0;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(12.0, 4.0);
        if empty {
            ui.label(RichText::new("0 matched · no changes").size(11.5).color(p.secondary));
        } else {
            ui.label(RichText::new(format!("{} matched · {} changed", cnt.matched, cnt.changed)).size(11.5).color(p.text));
        }
        match badge(cnt.matched, cnt.changed, passed) {
            Badge::Failed => failed(ui),
            Badge::Verified => {
                ui.label(RichText::new("✓ Verified").size(11.5).color(p.play));
            }
            Badge::Neutral => {}
        }
        match diff {
            Some(FileDiffKind::ByteIdentical) if !empty => {
                ui.label(RichText::new("No .osu changes").small().color(p.muted));
            }
            Some(FileDiffKind::LineEndingsOnly) => {
                ui.label(RichText::new("Line endings only").small().color(p.muted));
            }
            _ => {}
        }
        for (tone, text) in target_count_items(cnt).into_iter().skip(1) {
            draw_count_dot(ui, tone, &text);
        }
        if hits.left_out > 0 {
            draw_count_dot(ui, CountTone::Kept, &format!("{} don't fit", hits.left_out));
        }
        if let Some(pct) = target_coverage_pct(cnt) {
            ui.label(RichText::new(format!("{pct}% covered")).size(11.5).family(crate::theme::semi_family()).color(p.secondary));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{Badge, badge};
    use crate::smoke_tests::{build_harness, copy_synthetic_multi_diff, open_copied_map};
    use dawsu_test_support::Scratch;
    use egui_kittest::kittest::Queryable;

    #[test]
    fn failure_takes_precedence_even_on_empty_targets() {
        assert_eq!(badge(0, 0, Some(false)), Badge::Failed);
        assert_eq!(badge(0, 0, Some(true)), Badge::Neutral);
        assert_eq!(badge(1, 0, Some(true)), Badge::Verified);
        assert_eq!(badge(0, 1, Some(true)), Badge::Verified);
        assert_eq!(badge(3, 2, None), Badge::Neutral);
    }
    #[test]
    fn t9_zero_match_card_explains_once() {
        let scratch = Scratch::new("export-zero-match");
        let (source, target) = copy_synthetic_multi_diff(&scratch);
        // A target with no objects cannot receive fallback sounds or volume changes.
        let contents = std::fs::read_to_string(&target).unwrap();
        let (header, _) = contents.split_once("[HitObjects]").unwrap();
        std::fs::write(&target, format!("{header}[HitObjects]\n")).unwrap();
        let mut harness = build_harness(&scratch);
        open_copied_map(&mut harness, source);
        super::super::smoke::open_export(&mut harness);
        let target = target.canonicalize().unwrap();
        let plan = &harness.state().app.export_status().preview.unwrap().plan;
        let [counts] = plan.targets.as_slice() else { panic!("expected one target, got {:?}", plan.targets) };
        assert_eq!(counts.path, target);
        assert_eq!((counts.matched, counts.changed), (0, 0));
        assert!(plan.files.iter().any(|f| f.path == target && f.verification().is_some_and(|v| v.passed)));
        // Render the actual sibling card outside the scrolling options pane.
        let card = egui_kittest::Harness::builder().with_context_setup(crate::theme::apply).with_size(eframe::egui::vec2(600.0, 300.0)).build_ui(|ui| {
            super::super::draw_target_card(
                ui,
                &target,
                &mut Default::default(),
                Some(plan),
                &Default::default(),
                false,
                560.0,
                false,
                &mut None,
                &mut Default::default(),
                &mut Default::default(),
            );
        });
        assert_eq!(card.query_all_by_label("0 matched · no changes").count(), 1);
        assert!(card.query_by_label("✓ Verified").is_none());
    }
}
