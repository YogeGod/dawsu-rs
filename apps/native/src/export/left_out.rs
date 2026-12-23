//! What Export leaves out, in the window's words: hits that keep the sound the map has, and
//! difficulties it skips.

use dawsu_application::output::{HitCounts, WritePlan};
use std::path::{Path, PathBuf};

/// The hits of each difficulty in a preview, counted once per preview.
pub(super) type Hits = Vec<(PathBuf, HitCounts)>;

pub(super) fn hits_of(hits: &Hits, path: &Path) -> HitCounts {
    hits.iter().find(|(of, _)| of == path).map(|(_, counts)| *counts).unwrap_or_default()
}

/// "2 hits keep the sound the map has now", or `None` when every hit fits. `base` is the new
/// hitsound difficulty, which has no older sound to keep.
pub(super) fn footer_text(hits: &Hits, base: Option<&Path>) -> Option<String> {
    let (mut kept, mut others, mut not_in_base) = (0, 0, 0);
    for (path, counts) in hits {
        if Some(path.as_path()) == base {
            not_in_base += counts.left_out;
        } else {
            kept += counts.left_out;
            others += counts.others_left_out;
        }
    }
    let parts = [
        (kept, "hit keeps the sound the map has now", "hits keep the sound the map has now"),
        (others, "other object keeps its sound", "other objects keep their sound"),
        (not_in_base, "hit is not in [Hitsounds]", "hits are not in [Hitsounds]"),
    ];
    let shown = parts.iter().filter(|(count, ..)| *count > 0).map(|(count, one, many)| format!("{count} {}", if *count == 1 { one } else { many }));
    Some(shown.collect::<Vec<_>>().join(" · ")).filter(|text| !text.is_empty())
}

/// Why Export does not write this difficulty.
pub(super) fn skipped_text(plan: Option<&WritePlan>, target: &Path) -> Option<String> {
    let skipped = plan?.skipped.iter().find(|skipped| skipped.path == target)?;
    Some(format!("Skipped: {}.", skipped.reason.trim_end_matches('.')))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::smoke_tests::{build_harness, open_copied_map, step_until};
    use dawsu_test_support::Scratch;
    use egui_kittest::kittest::Queryable;
    use std::time::Duration;

    fn left_out(path: &str, left_out: usize, others_left_out: usize) -> (PathBuf, HitCounts) {
        (PathBuf::from(path), HitCounts { written: 10, left_out, others_left_out, ..HitCounts::default() })
    }

    #[test]
    fn the_footer_says_what_keeps_its_sound() {
        let base = Path::new("Hitsounds.osu");
        assert_eq!(footer_text(&vec![left_out("a.osu", 0, 0)], None), None);
        assert_eq!(footer_text(&vec![left_out("a.osu", 1, 0)], None).as_deref(), Some("1 hit keeps the sound the map has now"));
        assert_eq!(
            footer_text(&vec![left_out("a.osu", 2, 1)], None).as_deref(),
            Some("2 hits keep the sound the map has now · 1 other object keeps its sound")
        );
        let with_base = vec![left_out("Hitsounds.osu", 1, 0), left_out("a.osu", 0, 3)];
        assert_eq!(footer_text(&with_base, Some(base)).as_deref(), Some("3 other objects keep their sound · 1 hit is not in [Hitsounds]"));
    }

    fn difficulty(mode: u8, version: &str, timing: &str, objects: &str) -> String {
        format!(
            "osu file format v14\n\n[General]\nMode:{mode}\nSampleSet: Soft\n\n[Metadata]\nTitle:Fit\nArtist:dawsu!\nCreator:Tests\nVersion:{version}\n\n[Difficulty]\nCircleSize:4\nSliderMultiplier:1\nSliderTickRate:1\n\n[Events]\n\n[TimingPoints]\n{timing}\n\n[HitObjects]\n{objects}\n"
        )
    }

    /// A hit without room and a mania difficulty: the button still exports the rest.
    #[test]
    fn export_goes_on_and_shows_what_it_leaves_out() {
        let scratch = Scratch::new("kittest-export-left-out");
        let folder = scratch.path("mapset");
        std::fs::create_dir_all(&folder).unwrap();
        let file = |name: &str, text: String| {
            let path = folder.join(format!("dawsu! - Fit (Tests) [{name}].osu"));
            std::fs::write(&path, text).unwrap();
            path
        };
        let circles = |sound: u8| format!("256,192,1000,1,{sound},0:0:0:0:\n256,192,3000,1,{sound},0:0:0:0:");
        let source = file("Hitsounds", difficulty(0, "Hitsounds", "0,500,4,2,0,70,1,0", &circles(8)));
        // Its own line at 3005 ms sits where the skin clap at 3000 needs a green line.
        let hard = file("Hard", difficulty(0, "Hard", "0,500,4,2,2,70,1,0\n3005,-100,4,2,2,70,0,0", &circles(2)));
        file("4K", difficulty(3, "4K", "0,500,4,2,0,70,1,0", "64,192,1000,1,0,0:0:0:0:"));

        let mut harness = build_harness(&scratch);
        open_copied_map(&mut harness, source);
        super::super::smoke::open_export(&mut harness);
        assert!(harness.query_by_label("1 hit keeps the sound the map has now").is_some());
        assert_eq!(harness.query_all_by_label_contains("Skipped: this is an osu!mania difficulty").count(), 1);
        harness.get_by_label("Show times").click();
        harness.run_steps(2);
        assert_eq!(harness.query_all_by_label_contains("• Hard · 00:03.000 · ").count(), 1);

        harness.get_by_label("Export 1 difficulty").click();
        step_until(&mut harness, Duration::from_secs(10), |native| native.app.export_status().written == Some(1));
        let written = std::fs::read_to_string(&hard).unwrap();
        assert!(written.contains("256,192,1000,1,8,") && written.contains("256,192,3000,1,2,0:0:0:0:"), "{written}");
    }
}
