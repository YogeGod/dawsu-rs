//! The active difficulty's cached data for the main timeline and the Objects strip.
use dawsu_application::Application;
use eframe::egui;

/// The song row and the overview's data, read once when a map opens.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub duration_ms: f64,
    /// Whole Kiai periods, independent of bookmarks, clipped to playable time.
    pub kiai: Vec<(f64, f64)>,
    /// The waveform's peaks, evenly spread over `duration_ms`.
    pub peaks: Vec<f32>,
    /// Circles and slider heads (`kind`, time), and slider bodies and spinners (start, end).
    pub objects: Vec<(&'static str, f64)>,
    /// The times Snap mode Objects snaps to (`Composer::object_times`), sorted: its lines.
    pub snap_objects: Vec<f64>,
    pub spans: Vec<(f64, f64)>,
    /// Every moment's time and volume, for the overview strip.
    pub moments: Vec<(f64, i32)>,
    /// Each object point (kind, time, object) and each object's combo number, for the hit card.
    pub points: Vec<(&'static str, f64, usize)>,
    /// Song point indices per slider in node order (head, repeats, tail).
    pub slider_points: std::collections::HashMap<usize, Vec<usize>>,
    pub combos: Vec<u32>,
    /// Each object's combo colour, and each span's kind and object (the Song row's objects).
    pub colours: Vec<egui::Color32>,
    pub gameplay_spans: Vec<(&'static str, f64, f64, usize)>,
    /// The longest span, for culling the time-sorted `gameplay_spans` (P2-05).
    pub max_span_ms: f64,
    /// Cached slider tick timestamps (ms) keyed by hit-object index (computed once in `song()`).
    pub slider_ticks: std::collections::HashMap<usize, Vec<f64>>,
}

pub fn song(app: &Application) -> Song {
    let Some(document) = app.document() else { return Song::default() };
    let overlay = dawsu_application::presentation::gameplay_overlay(document);
    let combo = dawsu_application::presentation::combo_overlay(document);
    // Sliders come before spinners in the overlay; sort by start so the row can cull (P2-05).
    let mut gameplay_spans = overlay.spans.clone();
    gameplay_spans.sort_by(|a, b| a.1.total_cmp(&b.1));
    let index_by_line: std::collections::HashMap<_, _> = document.file.hit_objects().iter().enumerate().map(|(i, o)| (o.line(), i)).collect();
    let slider_ticks = document
        .composer
        .hitsounds()
        .bodies()
        .iter()
        .filter_map(|b| Some((*index_by_line.get(&b.object().line())?, b.ticks().iter().map(|t| t.ms()).collect())))
        .collect();
    // gameplay_overlay keeps the stable time order of the decoded slider nodes.
    let mut slider_points = std::collections::HashMap::<_, Vec<_>>::new();
    for (at, &(kind, _, object)) in overlay.points.iter().enumerate() {
        if kind == "slider" {
            slider_points.entry(object).or_default().push(at);
        }
    }
    let duration = app.duration_ms();
    let mut kiai = dawsu_application::mapset_overview::kiai_intervals(&document.file.timing_points(), duration);
    kiai.retain_mut(|(start, end)| {
        *start = start.max(0.);
        *start < *end
    });
    Song {
        duration_ms: duration.max(document.duration_ms()),
        kiai,
        peaks: app.active_waveform().iter().map(|bin| bin.peak).collect(),
        objects: overlay.points.iter().map(|&(kind, time, _)| (kind, time)).collect(),
        snap_objects: document.composer.object_times().iter().map(|t| t.ms()).collect(),
        spans: overlay.spans.iter().map(|&(_, start, end, _)| (start, end)).collect(),
        moments: document.composer.hitsounds().moments().iter().map(|m| (m.time().ms(), m.volume())).collect(),
        points: overlay.points.clone(),
        slider_points,
        combos: combo.objects.iter().map(|&(number, _)| number).collect(),
        colours: combo
            .objects
            .iter()
            .map(|&(_, index)| combo.colours.get(index).and_then(|c| crate::wave::hex_colour(c)).unwrap_or(crate::wave::OBJECT_WHITE))
            .collect(),
        max_span_ms: gameplay_spans.iter().map(|s| s.2 - s.1).fold(0.0, f64::max),
        gameplay_spans,
        slider_ticks,
    }
}

/// The times of the object lines, sorted: in Snap mode Objects exactly the snap targets (so every
/// line is a place an edit can land, and every such place has a line); otherwise the Song row's
/// circles and slider points (View > Object lines).
pub fn object_line_times<'a>(app: &Application, song: &'a Song) -> std::borrow::Cow<'a, [f64]> {
    if app.document().is_some_and(crate::grid::objects_mode) {
        std::borrow::Cow::Borrowed(&song.snap_objects)
    } else {
        std::borrow::Cow::Owned(song.objects.iter().map(|o| o.1).collect())
    }
}
