//! Step through the parts of the one selected slider: its head, each repeat and its tail.
//! A part is the slider and its node, never a time: two parts, or another object, can share one.

use crate::Application;
use dawsu_foundation::{Hitsound, SampleIdentity, Sound};
use dawsu_hitsounding::Place;
use dawsu_osu_format::LineId;

/// Cache the decoded moment for painting, but check its identity after edits or Undo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Cursor {
    pub(super) node: usize,
    moments: Vec<usize>,
}

/// The part the arrows and W, E and R are on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliderPart {
    pub object: usize,
    /// 0 is the head, `last` the tail, and the repeats are between them.
    pub node: usize,
    pub last: usize,
    pub time_ms: f64,
    pub volume: i32,
    pub whistle: bool,
    pub finish: bool,
    pub clap: bool,
}

impl SliderPart {
    /// "Head", "Repeat 2 of 3" or "Tail".
    pub fn name(&self) -> String {
        match self.node {
            0 => "Head".into(),
            node if node == self.last => "Tail".into(),
            node => format!("Repeat {node} of {}", self.last - 1),
        }
    }
}

impl Application {
    /// The slider and node being stepped through, or none while the keys are for whole objects.
    pub fn slider_part_node(&self) -> Option<(usize, usize)> {
        let object = self.only_song_object()?;
        self.editor_view.song_object_selection.part.as_ref().map(|cursor| (object, cursor.node))
    }

    /// Whether exactly one object is selected and it is a slider.
    pub fn can_step_slider_parts(&self) -> bool {
        self.only_song_object()
            .is_some_and(|object| self.document().is_some_and(|doc| doc.file.hit_objects_shared().get(object).is_some_and(|o| o.slider().is_some())))
    }

    pub fn slider_part(&self) -> Option<SliderPart> {
        self.slider_part_at(self.slider_part_node()?.1)
    }

    /// The current sounds on any visible node of the slider being stepped through.
    pub fn slider_part_at(&self, node: usize) -> Option<SliderPart> {
        let (object, _) = self.slider_part_node()?;
        let cursor = self.editor_view.song_object_selection.part.as_ref()?;
        let doc = self.document()?;
        let line = doc.file.hit_objects_shared().get(object)?.line();
        let moments = doc.composer.hitsounds().moments();
        let moment = match moments.get(*cursor.moments.get(node)?) {
            Some(m) if matches!(m.place(), Place::SliderNode { object, node: n } if object.line() == line && n == node) => m,
            _ => moments.get(*self.slider_nodes(object).get(node)?)?,
        };
        let has = |sound| moment.hits().any(|lane| matches!(lane, SampleIdentity::Standard { sound: s, .. } if *s == Sound::Hit(sound)));
        Some(SliderPart {
            object,
            node,
            last: cursor.moments.len() - 1,
            time_ms: moment.time().ms(),
            volume: moment.reference_volume(),
            whistle: has(Hitsound::Whistle),
            finish: has(Hitsound::Finish),
            clap: has(Hitsound::Clap),
        })
    }

    /// Goes to part `node` of the one selected slider, and starts the stepping when it is off.
    /// Returns the part's time.
    pub fn go_to_slider_part(&mut self, node: usize) -> Option<f64> {
        if self.jobs.busy || self.is_stroke_open() {
            return None;
        }
        let nodes = self.slider_nodes(self.only_song_object()?);
        if nodes.len() < 2 {
            return None;
        }
        let time_ms = self.document()?.composer.hitsounds().moments()[*nodes.get(node)?].time().ms();
        let cursor = Cursor { node, moments: nodes };
        if self.editor_view.song_object_selection.part.as_ref() != Some(&cursor) {
            self.editor_view.song_object_selection.part = Some(cursor);
            self.bump_view_revision();
        }
        Some(time_ms)
    }

    /// The part before (`dir < 0`) or after this one. Stops at the head and at the tail.
    pub fn step_slider_part(&mut self, dir: i32) -> Option<f64> {
        let part = self.slider_part()?;
        self.go_to_slider_part(if dir < 0 { part.node.saturating_sub(1) } else { (part.node + 1).min(part.last) })
    }

    /// Ends the stepping. The slider stays selected.
    pub fn end_slider_parts(&mut self) {
        if self.editor_view.song_object_selection.part.take().is_some() {
            self.bump_view_revision();
        }
    }

    fn only_song_object(&self) -> Option<usize> {
        let mut selected = self.selected_song_objects().iter();
        selected.next().copied().filter(|_| selected.next().is_none())
    }

    /// The moments of the slider's parts, head first. Empty when `object` is not a slider.
    fn slider_nodes(&self, object: usize) -> Vec<usize> {
        let nodes = || {
            let document = self.document()?;
            let line: LineId = document.file.hit_objects_shared().get(object)?.line();
            let hits = document.composer.hitsounds();
            let body = hits.bodies().iter().find(|body| body.object().line() == line)?;
            // The moments are in time order: only those of the slider's own time are read.
            let from = hits.moments().partition_point(|m| m.time().ms() < body.start().ms() - 1.0);
            let mut nodes: Vec<(usize, usize)> = hits.moments()[from..]
                .iter()
                .take_while(|m| m.time().ms() <= body.end().ms() + 1.0)
                .enumerate()
                .filter_map(|(at, m)| match m.place() {
                    Place::SliderNode { object, node } if object.line() == line => Some((node, from + at)),
                    _ => None,
                })
                .collect();
            nodes.sort_unstable();
            nodes.iter().enumerate().all(|(at, (node, _))| at == *node).then(|| nodes.into_iter().map(|(_, moment)| moment).collect())
        };
        nodes().unwrap_or_default()
    }
}
