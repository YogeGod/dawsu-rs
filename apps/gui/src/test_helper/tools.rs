//! The helper's pointer tools across one pass (plan 3.4, S3): "Point at it", the box tool and
//! Claude's highlights. Each step runs where egui allows it:
//!
//! 1. `input_hook` ([`Tools::input`]): takes the press and release, turns AccessKit on.
//! 2. `end_frame` ([`Tools::capture`]): reads egui's hit test of this pass at the click.
//! 3. `output_hook` ([`Tools::output`]): resolves the pick and waiting highlights in the tree.
//! 4. `end_frame` of the next pass ([`Tools::take_picked`], [`Tools::paint`]): hands the pick to
//!    the panel and draws the outlines (a layer painter, no widget).
//!
//! The ROOT-only gate is the caller's: in the hooks it comes from the pass's own `RawInput`,
//! because `Context::viewport_id()` is not the pass's viewport there.

use super::box_tool::{self, BoxTool};
use super::picker::{self, MAX_HIGHLIGHT_SECS, PICK_FLASH_SECS, Probe, TREE_WAIT_PASSES};
use dawsu_test_helper::protocol::{Element, HighlightTarget};
use eframe::egui::{self, Id, LayerId, Order, Pos2, RawInput, Rect};

/// The tools' state. Lives in the helper; only the egui thread touches it.
#[derive(Default)]
pub(crate) struct Tools {
    /// "Point at it" waits for the owner's click.
    pub(crate) pick_armed: bool,
    /// A taken press waits for its release (pick or box), possibly passes later.
    holding: bool,
    pub(crate) boxes: BoxTool,
    /// The click of the pick pass; `capture` reads egui's hit test there.
    probe_at: Option<Pos2>,
    /// The pick pass's hit test, resolved against the tree in `output`.
    pub(crate) probe: Option<Probe>,
    /// A finished pick, handed to the panel on the next pass.
    picked: Option<Element>,
    /// A highlight from Claude that waits for a tree.
    pub(crate) waiting: Option<Waiting>,
    /// The outline on screen.
    pub(crate) shown: Option<Shown>,
}

/// A highlight that waits for the AccessKit tree.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Waiting {
    pub(crate) target: HighlightTarget,
    pub(crate) seconds: f32,
    passes: u32,
}

/// An outline on screen: `rect` in points, for `seconds` from its first frame.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Shown {
    pub(crate) rect: Rect,
    pub(crate) seconds: f32,
    until: Option<f64>,
}

fn overlay_layer() -> LayerId {
    LayerId::new(Order::Tooltip, Id::unique("dawsu-test-helper-overlay"))
}

impl Tools {
    /// Arms "Point at it" (and puts the box tool away).
    pub(crate) fn arm_pick(&mut self) {
        self.pick_armed = true;
        self.boxes = BoxTool::Off;
    }

    /// A highlight from Claude, seconds clamped to [`MAX_HIGHLIGHT_SECS`].
    pub(crate) fn highlight(&mut self, target: HighlightTarget, seconds: f32) {
        self.waiting = Some(Waiting { target, seconds: seconds.clamp(0.0, MAX_HIGHLIGHT_SECS), passes: 0 });
    }

    /// Step 1, a ROOT pass's input. `free(pos)`: the press lands on the helper's own areas.
    pub(crate) fn input(&mut self, ctx: &egui::Context, input: &mut RawInput, free: impl Fn(Pos2) -> bool) {
        if self.pick_armed || self.waiting.is_some() || self.probe.is_some() {
            // Applies to this pass (S0); never turned off again (eframe turns it on for screen readers).
            ctx.enable_accesskit();
        }
        if self.boxes.wants_pointer() {
            self.boxes.input(input, &mut self.holding, free);
            return;
        }
        if !self.pick_armed && !self.holding {
            return;
        }
        let grab = box_tool::grab(input, &mut self.holding, free);
        if !self.pick_armed {
            return;
        }
        if grab.escape {
            self.pick_armed = false;
        } else if let Some(pos) = grab.press {
            self.pick_armed = false;
            self.probe_at = Some(pos);
        }
    }

    /// Step 2, at the end of the pick pass: egui's hit test at the click. `own(id)`: the widget
    /// belongs to the helper.
    pub(crate) fn capture(&mut self, ctx: &egui::Context, own: impl Fn(Id) -> bool) {
        let Some(pos) = self.probe_at.take() else { return };
        let (hovered, around): (Vec<Id>, Vec<Id>) =
            ctx.interaction_snapshot(|s| (s.hovered.iter().copied().collect(), s.contains_pointer.iter().copied().collect()));
        let own = hovered.iter().chain(&around).copied().filter(|id| own(*id)).map(|id| id.value()).collect();
        let value = |ids: Vec<Id>| ids.into_iter().map(|id| id.value()).collect();
        self.probe = Some(Probe { pos, hovered: value(hovered), around: value(around), own, ppp: ctx.pixels_per_point(), waited: 0 });
    }

    /// Step 3, a ROOT pass's output: resolves the pick and a waiting highlight. Returns a chat
    /// line when a highlight found nothing.
    pub(crate) fn output(&mut self, ctx: &egui::Context, output: &egui::FullOutput) -> Option<String> {
        if self.probe.is_none() && self.waiting.is_none() {
            return None;
        }
        // The tree is read only here: on the pick pass and while a highlight waits.
        let nodes = output.platform_output.accesskit_update.as_ref().map(picker::tree_nodes);
        ctx.request_repaint_of(egui::ViewportId::ROOT);
        if let Some(probe) = self.probe.as_mut() {
            if nodes.is_some() || probe.waited >= TREE_WAIT_PASSES {
                self.picked = Some(probe.resolve(nodes.as_deref()));
                self.probe = None;
            } else {
                probe.waited += 1;
            }
        }
        let waiting = self.waiting.as_mut()?;
        let Some(nodes) = nodes else {
            waiting.passes += 1;
            return (waiting.passes > TREE_WAIT_PASSES).then(|| {
                let waiting = self.waiting.take().expect("checked above");
                format!("Claude pointed at {}, but the app has no element list to find it.", picker::describe_target(&waiting.target))
            });
        };
        let waiting = self.waiting.take().expect("checked above");
        match picker::find_highlight(&nodes, &waiting.target) {
            Some(rect) => {
                self.shown = Some(Shown { rect, seconds: waiting.seconds, until: None });
                None
            }
            None => Some(format!("Claude pointed at {}, but it is not on screen.", picker::describe_target(&waiting.target))),
        }
    }

    /// Step 4: the finished pick, once. It is also outlined for a moment.
    pub(crate) fn take_picked(&mut self) -> Option<Element> {
        let element = self.picked.take()?;
        if let Some(rect) = picker::rect_from_wire(&element.rect_points) {
            self.shown = Some(Shown { rect, seconds: PICK_FLASH_SECS, until: None });
        }
        Some(element)
    }

    /// Step 4: draws the highlight outline and the box being dragged, and keeps the frames
    /// coming only while something moves or waits.
    pub(crate) fn paint(&mut self, ctx: &egui::Context, color: egui::Color32) {
        let now = ctx.input(|i| i.time);
        let painter = ctx.layer_painter(overlay_layer());
        if let Some(shown) = self.shown.as_mut() {
            let until = *shown.until.get_or_insert(now + f64::from(shown.seconds));
            if now < until {
                picker::paint_outline(&painter, shown.rect, color, now);
                ctx.request_repaint();
            } else {
                self.shown = None;
            }
        }
        if let Some(rect) = self.boxes.rect() {
            // Outside the box, so a recording of the box never shows its own outline (S4).
            painter.rect_stroke(rect.expand(2.0), 0.0, egui::Stroke::new(2.0, color), egui::StrokeKind::Outside);
        }
        if self.waiting.is_some() || self.probe.is_some() || self.probe_at.is_some() {
            ctx.request_repaint();
        }
    }
}
