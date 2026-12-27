//! The introduction on the first map: three steps on the Overview that cannot be skipped. It names
//! the opened difficulty, its Open in editor button, and where Save, Export and Help are.

use super::TourTransition;
use crate::Native;
use crate::overview_screen::Screen;
use crate::tour_catalog::{CardSide, TourStage, TourStep};
use crate::tour_targets::TourTarget;

pub(crate) fn steps() -> Vec<TourStep> {
    let step = |target, side, title, body: &str, slug| TourStep {
        chapter: "Getting started",
        target,
        side,
        title,
        body: body.into(),
        slug,
        stage: TourStage::overview(),
    };
    vec![
        step(
            TourTarget::OverviewSelected,
            CardSide::Right,
            "This is the difficulty you opened",
            "Each row shows one difficulty and its hitsounds. The highlighted row is the difficulty you chose.",
            "picked-difficulty",
        ),
        step(
            TourTarget::OverviewOpen,
            CardSide::Below,
            "Open in editor",
            "After the introduction, click Open in editor or press Enter to edit this difficulty. Press F2 to return to Overview.",
            "open-in-editor",
        ),
        step(
            TourTarget::HeaderActions,
            CardSide::Below,
            "Save, Export and Help",
            "Save writes the open difficulty. Export lets you preview and copy its hitsounds to other difficulties. For the full tour, choose Help → Quick start tour.",
            "save-export-help",
        ),
    ]
}

impl Native {
    /// Shows the Overview for the introduction, then the screen that was there before. Nothing else
    /// of the layout changes.
    pub(crate) fn apply_intro_transition(&mut self, transition: TourTransition) {
        match transition {
            TourTransition::Stage(_) => {
                if self.quick.intro_came_from.is_none() {
                    self.quick.intro_came_from = Some((self.overview.screen, self.keys_mode));
                }
                self.keys_mode = false;
                self.overview.screen = Screen::Overview;
                let open = self.app.document().map(|d| d.path.clone());
                self.overview.show_selected(open);
            }
            TourTransition::Finished => {
                if let Some((screen, keys_mode)) = self.quick.intro_came_from.take() {
                    self.overview.screen = screen;
                    self.keys_mode = keys_mode;
                }
            }
        }
    }
}
