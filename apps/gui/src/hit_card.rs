//! The hit card: hovering a hit on a lane shows its lane and set, its time, its volume and the object
//! it sits on, above the hit, after the usual tooltip wait.

use eframe::egui::{self, RichText};

/// `tooltipDelay` (states.md Tooltips): a card waits 500 ms, or shows at once when the last one
/// closed under 1 s ago. Times in milliseconds.
pub fn tooltip_delay(now: f64, last_hidden: Option<f64>) -> f64 {
    if last_hidden.is_some_and(|hidden| now - hidden < 1000.0) { 0.0 } else { 500.0 }
}

/// `hitObjectName`: what a hit's moment sits on, as the Song row shows it: "circle 3", "slider 2"
/// (its head), "slider 2 end" or "slider 2 repeat", "spinner end"; "no object" without one.
/// `points` are the objects' points (kind, time, object), `combos` each object's combo number.
pub fn object_name(time: f64, on_object: bool, points: &[(&'static str, f64, usize)], combos: &[u32]) -> String {
    if !on_object {
        return "no object".into();
    }
    // The first point at that time, as Tauri's index keeps the first.
    let Some(&(kind, _, object)) = points.iter().find(|p| p.1 == time) else { return "spinner end".into() };
    let name = match combos.get(object).filter(|&&n| n != 0) {
        Some(number) => format!("{kind} {number}"),
        None => kind.to_string(),
    };
    if kind != "slider" {
        return name;
    }
    let nodes = points.iter().filter(|p| p.0 == "slider" && p.2 == object).map(|p| p.1);
    let (min, max) = nodes.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), t| (lo.min(t), hi.max(t)));
    if time == min {
        name
    } else if time == max {
        name + " end"
    } else {
        name + " repeat"
    }
}

/// The card for one hit: line one the lane (and its set) with the time, line two the detail.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub title: String,
    pub time: String,
    pub detail: String,
    /// Optional sample-set merge note when `show_set_merges` is enabled.
    pub merge_note: Option<String>,
    /// The hit's centre on screen; the card sits above it.
    pub at: egui::Pos2,
}

impl Card {
    pub(crate) fn for_hit(row: &crate::timeline::Row, hit: usize, time: f64, object: &str, on_object: bool, at: egui::Pos2, rendered: bool) -> Card {
        let set = row.group.map(crate::lanes::folder_name).filter(|_| !row.set.is_empty());
        let volume = row.gains.get(hit).copied().unwrap_or(0);
        let mut card = Self::new(row.hit_name(hit), set, time, volume, object, on_object, at);
        if rendered {
            card.detail = format!("File playback {volume}% · source volumes already mixed in · {object}");
        }
        card
    }

    pub fn new(name: &str, set: Option<&str>, time: f64, volume: i32, object: &str, on_object: bool, at: egui::Pos2) -> Card {
        Card {
            title: match set {
                Some(set) => format!("{name} · {set}"),
                None => name.to_string(),
            },
            time: crate::transport::clock(time),
            detail: format!("Volume {volume}% · {}{object}", if on_object { "on " } else { "" }),
            merge_note: None,
            at,
        }
    }

    pub fn with_merge_note(mut self, merge_note: Option<String>) -> Self {
        self.merge_note = merge_note;
        self
    }
}

/// When the card shows: the hit it is for, when that hit was first hovered, whether a card shows
/// now and when the last one closed (all in milliseconds of the UI clock).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Timing {
    hit: Option<(usize, u64)>,
    ready_at: f64,
    shown: bool,
    hidden_at: Option<f64>,
}

/// Shows `card` (the hovered hit `hit`, a scene row and its time) once its wait is over; `None`
/// hides it. Moving from one hit to the next keeps a shown card showing.
pub fn show(ctx: &egui::Context, timing: &mut Timing, hit: Option<(usize, f64)>, card: Option<Card>) {
    let now = ctx.input(|i| i.time) * 1000.0;
    let (Some((row, time)), Some(card)) = (hit, card) else {
        if timing.shown {
            timing.hidden_at = Some(now);
        }
        *timing = Timing { hidden_at: timing.hidden_at, ..Timing::default() };
        return;
    };
    let key = (row, time.to_bits());
    if timing.hit != Some(key) {
        timing.hit = Some(key);
        timing.ready_at = now + if timing.shown { 0.0 } else { tooltip_delay(now, timing.hidden_at) };
    }
    if now < timing.ready_at {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64((timing.ready_at - now) / 1000.0));
        return;
    }
    timing.shown = true;
    // Centred above the hit, 14 px clear of it, kept inside the window.
    egui::Area::new(egui::Id::unique("hit-card"))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .pivot(egui::Align2::CENTER_BOTTOM)
        .fixed_pos(card.at - egui::vec2(0.0, 14.0))
        .constrain(true)
        .show(ctx, |ui| {
            crate::theme::popover().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&card.title).strong());
                    ui.add_space(10.0);
                    ui.label(RichText::new(&card.time).weak());
                });
                ui.label(RichText::new(&card.detail).weak());
                if let Some(note) = &card.merge_note {
                    ui.label(RichText::new(note).color(crate::timeline_merges::MERGE_AMBER));
                }
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tauri's hit-card test: the wait, and the card's two lines.
    #[test]
    fn the_card_waits_and_reads_as_tauri_s() {
        assert_eq!(tooltip_delay(10_000.0, None), 500.0);
        assert_eq!(tooltip_delay(10_000.0, Some(9_200.0)), 0.0);
        assert_eq!(tooltip_delay(10_000.0, Some(8_900.0)), 500.0);
        let card = Card::new("Clap", Some("Normal set"), 100.0, 60, "circle 1", true, egui::Pos2::ZERO);
        assert_eq!((card.title.as_str(), card.time.as_str(), card.detail.as_str()), ("Clap · Normal set", "00:00.100", "Volume 60% · on circle 1"));
        assert_eq!(Card::new("Kick", None, 0.0, 5, "no object", false, egui::Pos2::ZERO).detail, "Volume 5% · no object");
        let merged = Card::new("Whistle", Some("Soft set"), 1000.0, 80, "circle 1", true, egui::Pos2::ZERO)
            .with_merge_note(Some("Merged into Soft additions (Soft Whistle + Drum Clap)".into()));
        assert_eq!(merged.merge_note.as_deref(), Some("Merged into Soft additions (Soft Whistle + Drum Clap)"));
    }

    /// `hitObjectName`: circles by combo number, a slider's head, repeat and end, a spinner's end.
    #[test]
    fn a_hit_names_the_object_it_sits_on() {
        let points = [("circle", 100.0, 0), ("slider", 200.0, 1), ("slider", 300.0, 1), ("slider", 400.0, 1), ("spinner", 500.0, 2)];
        let combos = [3, 4, 0];
        let name = |t| object_name(t, true, &points, &combos);
        assert_eq!(name(100.0), "circle 3");
        assert_eq!(name(200.0), "slider 4");
        assert_eq!(name(300.0), "slider 4 repeat");
        assert_eq!(name(400.0), "slider 4 end");
        assert_eq!(name(500.0), "spinner");
        assert_eq!(name(900.0), "spinner end");
        assert_eq!(object_name(100.0, false, &points, &combos), "no object");
    }
}
