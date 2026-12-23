//! The Mixer's colors, taken from the color scheme in use.

use crate::schemes::{contrast32, lifted, text_on};
use crate::theme::{Palette, palette};
use eframe::egui::{Color32, Stroke};
use std::cell::Cell;

/// The Hitsounds bus keeps its orange in every scheme, as the lanes keep their own colors.
const HITSOUNDS: Color32 = Color32::from_rgb(0xff, 0xc5, 0x68);

/// The back of a strip, and the ink of its name on it.
#[derive(Clone, Copy)]
pub(super) struct Tone {
    pub back: Color32,
    pub ink: Color32,
}

#[derive(Clone, Copy)]
pub(super) struct Look {
    pub p: Palette,
    /// The header and the Master.
    pub bar: Color32,
    /// Behind a meter and in a fader's rail.
    pub well: Color32,
    /// The name of a colored strip you don't hear, and an effect that is off.
    pub dim: Color32,
    /// The name of a plain lane you don't hear. It must differ from `lane.ink`, which is grey too.
    pub dim_lane: Color32,
    /// The filled part of the active lane's fader rail.
    pub rail: Color32,
    /// The accent as text on a button.
    pub accent_text: Color32,
    /// The Mixer tab, and a header button that is on.
    pub lit: (Color32, Stroke, Color32),
    pub song: Tone,
    pub hitsounds: Tone,
    /// The lane you work on, a lane with selected hits, and any other lane.
    pub active: Tone,
    pub picked: Tone,
    pub lane: Tone,
}

impl Look {
    fn of(p: &Palette) -> Self {
        let tone = |color: Color32, much: f32| {
            let back = p.chrome.lerp_to_gamma(color, much);
            Tone { back, ink: text_on(color, back) }
        };
        let (song, hitsounds) = (tone(p.teal, 0.06), tone(HITSOUNDS, 0.06));
        let (active, picked) = (tone(p.accent_mark(), 0.1), tone(p.hit_selection_text(p.chrome), 0.08));
        Self {
            p: *p,
            bar: p.chrome,
            well: p.top_bar_bg(),
            dim: [song, hitsounds, active, picked].iter().fold(p.muted, |ink, tone| text_on(ink, tone.back)),
            // Some schemes have nearly the same grey for `muted` and `secondary`.
            dim_lane: if contrast32(p.muted, p.secondary) >= 1.4 { p.muted } else { lifted(p.disabled, p.chrome, 3.2) },
            rail: lifted(p.accent, p.top_bar_bg(), 3.),
            accent_text: p.accent_text_on(p.hover),
            lit: crate::ribbon::active_face(p),
            song,
            hitsounds,
            active,
            picked,
            lane: Tone { back: p.chrome, ink: p.secondary },
        }
    }

    /// The look for the scheme in use, worked out again only when that changes.
    pub fn now() -> Self {
        thread_local!(static LAST: Cell<Option<Look>> = const { Cell::new(None) });
        let p = palette();
        LAST.get().filter(|look| look.p == p).unwrap_or_else(|| {
            let look = Self::of(&p);
            LAST.set(Some(look));
            look
        })
    }
}
