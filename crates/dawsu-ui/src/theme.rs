//! Shared palette, geometry, typography and egui visuals.

use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Visuals};

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// The `--dark-*` palette of tokens.css, under the names the `--editor-*` tokens give them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub canvas: Color32,
    pub panel: Color32,
    pub chrome: Color32,
    pub control: Color32,
    pub hover: Color32,
    pub selected: Color32,
    pub border: Color32,
    pub grid: Color32,
    pub grid_bg: Color32,
    /// Transparent selects the automatic editor grid. An explicit color can also be darker than the background.
    pub editor_grid_ink: Color32,
    pub major: Color32,
    pub ruler: Color32,
    pub ruler_bar: Color32,
    pub alternate_row: Color32,
    pub active_row: Color32,
    pub group: Color32,
    pub volume: Color32,
    pub overview: Color32,
    pub grid_sub: Color32,
    pub grid_beat: Color32,
    pub grid_bar: Color32,
    pub song_grid_sub: Color32,
    pub song_grid_beat: Color32,
    pub song_grid_bar: Color32,
    pub playhead: Color32,
    pub text: Color32,
    pub secondary: Color32,
    pub muted: Color32,
    pub disabled: Color32,
    /// The outline of an empty checkbox or an unchosen round button.
    pub outline: Color32,
    pub accent: Color32,
    pub accent_ink: Color32,
    pub focus: Color32,
    pub play: Color32,
    pub error: Color32,
    pub warning: Color32,
    /// Normal sounds.
    pub kick: Color32,
    /// Whistle.
    pub hat: Color32,
    /// Finish.
    pub percussion: Color32,
    pub clap: Color32,
    /// The song and its objects.
    pub teal: Color32,
    /// The ruler's L and R flags, and the cycle range while cycle is off.
    pub locator: Color32,
    /// The cycle range on the ruler while it loops (L before R).
    pub cycle: Color32,
    /// The cycle range on the ruler while it skips (R before L).
    pub reverse: Color32,
    /// The faint band a looping range draws over the lanes (`loop` in the schemes).
    pub cycle_tint: Color32,
}

pub const DARK: Palette = Palette {
    canvas: hex(0x0e0e10),
    panel: hex(0x151517),
    chrome: hex(0x1c1c1f),
    control: hex(0x242428),
    hover: hex(0x303036),
    selected: hex(0x3a3a41),
    border: hex(0x2b2b30),
    grid: hex(0x1a1a1d),
    grid_bg: hex(0x232628),
    editor_grid_ink: Color32::TRANSPARENT,
    major: hex(0x34343a),
    ruler: hex(0x08080a),
    ruler_bar: hex(0xf5f5f7),
    alternate_row: hex(0x151517),
    active_row: hex(0x26262a),
    group: hex(0x1c1c1f),
    volume: hex(0x0e0e10),
    overview: hex(0x151517),
    grid_sub: Color32::from_rgba_unmultiplied_const(255, 255, 255, 10),
    grid_beat: Color32::from_rgba_unmultiplied_const(255, 255, 255, 18),
    grid_bar: Color32::from_rgba_unmultiplied_const(255, 255, 255, 66),
    song_grid_sub: Color32::from_rgba_unmultiplied_const(255, 255, 255, 10),
    song_grid_beat: Color32::from_rgba_unmultiplied_const(255, 255, 255, 18),
    song_grid_bar: Color32::from_rgba_unmultiplied_const(255, 255, 255, 66),
    playhead: hex(0xf5f5f7),
    text: hex(0xf5f5f7),
    secondary: hex(0xc7c7cc),
    muted: hex(0x98989f),
    disabled: hex(0x6e6e75),
    outline: hex(0x6e6e75),
    accent: hex(0x5ac8fa),
    accent_ink: hex(0x08080a),
    focus: hex(0x8ee0ff),
    play: hex(0x34c759),
    error: hex(0xff453a),
    warning: hex(0xffd60a),
    kick: hex(0xf1ad67),
    hat: hex(0x9c9cfc),
    percussion: hex(0xa7d67d),
    clap: hex(0xe28dd1),
    teal: hex(0x4fd8d0),
    locator: hex(0x8e8e96),
    cycle: hex(0xffd60a),
    reverse: hex(0xff453a),
    cycle_tint: Color32::from_rgba_unmultiplied_const(0x5a, 0xc8, 0xfa, 0x14),
};

impl Palette {
    /// Hit selection is independent of the cyan active lane and the hit's volume colour.
    pub fn hit_selection_text(&self, background: Color32) -> Color32 {
        crate::contrast::text_on(hex(0xff87aa), background)
    }

    /// The accent drawn as text on the panel: a dark custom accent is raised to 4.5:1 there.
    /// The fill (`accent`) stays the color the user picked.
    pub fn accent_text(&self) -> Color32 {
        self.accent_text_on(self.panel)
    }

    /// The accent drawn as text on `bg` (an opaque fill such as `selected`), raised to 4.5:1 on it.
    pub fn accent_text_on(&self, bg: Color32) -> Color32 {
        crate::contrast::text_on(self.accent, bg)
    }

    /// The accent as an edge, a mark or a wash. A custom accent close to the panel is raised to 3:1.
    pub fn accent_mark(&self) -> Color32 {
        crate::contrast::lifted(self.accent, self.panel, 3.)
    }

    /// The focus color drawn as text or a focus outline on the panel, raised to 4.5:1 there.
    pub fn focus_text(&self) -> Color32 {
        crate::contrast::text_on(self.focus, self.panel)
    }

    fn is_obsidian_chrome(&self) -> bool {
        self.canvas == DARK.canvas && self.panel == DARK.panel && self.chrome == DARK.chrome
    }

    fn is_dark_ui(&self) -> bool {
        let sum = |c: Color32| u16::from(c.r()) + u16::from(c.g()) + u16::from(c.b());
        sum(self.text) > sum(self.panel)
    }

    /// The Mixer's wells, and the top bar except with [`DARK`] (`header.rs` has its own colour there).
    pub fn top_bar_bg(&self) -> Color32 {
        if self.is_obsidian_chrome() {
            hex(0x08080a)
        } else if self.is_dark_ui() {
            self.canvas.lerp_to_gamma(Color32::BLACK, 0.38)
        } else {
            self.panel.lerp_to_gamma(Color32::BLACK, 0.08)
        }
    }

    /// Crisp 1 px separator line beneath the top bar (`#2c2c32` on Obsidian).
    pub fn bar_divider(&self) -> Color32 {
        if self.is_obsidian_chrome() { hex(0x2c2c32) } else { self.border.lerp_to_gamma(self.major, 0.35) }
    }

    /// The difficulty strip's buttons, and the background that toolbar text is made readable on.
    pub fn toolbar_bg(&self) -> Color32 {
        if self.is_obsidian_chrome() {
            hex(0x1e1e24)
        } else if self.chrome == self.control {
            let lift = if self.is_dark_ui() { Color32::WHITE } else { Color32::BLACK };
            self.chrome.lerp_to_gamma(lift, 0.04)
        } else {
            self.chrome.lerp_to_gamma(self.control, 0.35)
        }
    }

    /// Crisp 1 px bottom border beneath the toolbar (`#303038` on Obsidian).
    pub fn toolbar_border(&self) -> Color32 {
        if self.is_obsidian_chrome() { hex(0x303038) } else { self.border.lerp_to_gamma(self.major, 0.55) }
    }

    /// Mid-dark Base / Difficulty strip (`#141418` on Obsidian): distinct from both the lighter
    /// `#1e1e24` toolbar above and the deeper `#0e0e10` timeline canvas below.
    pub fn strip_bg(&self) -> Color32 {
        if self.is_obsidian_chrome() { hex(0x141418) } else { self.canvas.lerp_to_gamma(self.panel, 0.65) }
    }

    /// Crisp 1 px bottom border beneath the Base / Difficulty strip (`#28282f` on Obsidian).
    pub fn strip_border(&self) -> Color32 {
        if self.is_obsidian_chrome() { hex(0x28282f) } else { self.border }
    }

    /// Elevated card/row fill inside the Inspector and side panels (`#1f1f25` on Obsidian).
    pub fn inspector_card_bg(&self) -> Color32 {
        if self.is_obsidian_chrome() { hex(0x1f1f25) } else { self.chrome.lerp_to_gamma(self.control, 0.35) }
    }

    /// Crisp 1 px border around Inspector cards/rows (`#2c2c34` on Obsidian).
    pub fn inspector_card_border(&self) -> Color32 {
        if self.is_obsidian_chrome() { hex(0x2c2c34) } else { self.border.lerp_to_gamma(self.major, 0.35) }
    }

    /// Deep bottom status bar (`#0c0c0f` on Obsidian).
    pub fn status_bar_bg(&self) -> Color32 {
        if self.is_obsidian_chrome() {
            hex(0x0c0c0f)
        } else if self.is_dark_ui() {
            self.canvas.lerp_to_gamma(Color32::BLACK, 0.16)
        } else {
            self.panel.lerp_to_gamma(Color32::BLACK, 0.06)
        }
    }

    /// Crisp 1 px top divider above the bottom status bar (`#2a2a32` on Obsidian).
    pub fn status_bar_border(&self) -> Color32 {
        if self.is_obsidian_chrome() { hex(0x2a2a32) } else { self.border.lerp_to_gamma(self.major, 0.3) }
    }
}

/// The palette the app draws with now: `DARK` until a colour scheme replaces it.
static CURRENT: std::sync::RwLock<Palette> = std::sync::RwLock::new(DARK);

pub fn palette() -> Palette {
    SCOPED.get().unwrap_or_else(|| *CURRENT.read().unwrap_or_else(|e| e.into_inner()))
}

thread_local! {
    /// The palette of the screen being drawn, when it has its own (`with_palette`).
    static SCOPED: std::cell::Cell<Option<Palette>> = const { std::cell::Cell::new(None) };
}

/// Runs `draw` with `p` as the palette on this thread. The app's own palette stays as it is.
pub fn with_palette<R>(p: Palette, draw: impl FnOnce() -> R) -> R {
    struct Back(Option<Palette>);
    impl Drop for Back {
        fn drop(&mut self) {
            SCOPED.set(self.0);
        }
    }
    let _back = Back(SCOPED.replace(Some(p)));
    draw()
}

/// Puts `next` in use and on `ctx`'s widgets (Preferences › Colours).
pub fn set_palette(ctx: &egui::Context, next: Palette) {
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = next;
    apply_visuals(ctx);
}

/// A hit diamond's colour from its volume: blue at 0, purple at 50, red at 100.
pub fn volume_colour(volume: i32) -> Color32 {
    const LEVELS: [[f64; 3]; 3] = [[58.0, 108.0, 240.0], [154.0, 72.0, 216.0], [236.0, 58.0, 58.0]];
    let v = volume.clamp(0, 100);
    let i = usize::from(v >= 50);
    let mix = f64::from(v - 50 * i as i32) / 50.0;
    // JS `Math.trunc`: every channel stays within 0..=255, so the cast only drops the fraction.
    let channel = |c: usize| (LEVELS[i][c] + (LEVELS[i + 1][c] - LEVELS[i][c]) * mix).trunc() as u8;
    Color32::from_rgb(channel(0), channel(1), channel(2))
}

pub const MUTED_HIT: Color32 = hex(0x858585);

/// Lato Semibold (brand, titles, lane names, M and S...).
pub fn semi_family() -> FontFamily {
    FontFamily::Name("semibold".into())
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, semi_family())
}

/// The medium label style uses Lato Regular, as in Design C.
pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}

// Rounded rects take one of these three; `smoke_tests::one_radius` fails on a literal radius.
/// The corner radius of small controls: buttons, pills, toolbar groups, tiles, switches.
pub const RADIUS_SMALL: u8 = 6;
/// The corner radius of panels, cards, menus, popovers and dialogs.
pub const RADIUS_PANEL: u8 = 8;
/// The corner radius of thin data marks: meter bars, ticks, notes, slider tracks and accent bars.
pub const RADIUS_MARK: u8 = 2;
/// The spacing scale (owner, 2026-12-13: "way too crowded"): gaps are 4, 8, 12 or 16 px.
pub const SPACE_XS: f32 = 4.0;
pub const SPACE_S: f32 = 8.0;
pub const SPACE_M: f32 = 12.0;
pub const SPACE_L: f32 = 16.0;
/// The room between toolbar groups, at every toolbar width.
pub const GROUP_GAP: f32 = SPACE_S;
/// The room between controls inside one toolbar group (at least 6 px, owner).
pub const CONTROL_GAP: f32 = 6.0;
pub const PANEL_PAD: i8 = 12;
/// The radius that rounds `rect` fully (half its shorter side): stadium shapes that are round on
/// purpose, such as slider bodies and their selection outline, and progress bars.
pub fn radius_round(rect: egui::Rect) -> f32 {
    rect.height().min(rect.width()) * 0.5
}
/// Shared geometry for native chrome, menus and floating surfaces (one place: `docs/DESIGN.md`
/// "Shared style"). Controls are [`RADIUS_SMALL`] round; menus, popovers, dialogs and windows
/// [`RADIUS_PANEL`].
pub const CONTROL: CornerRadius = CornerRadius::same(RADIUS_SMALL);
/// Menu and popover corner radius.
pub const POPOVER: u8 = RADIUS_PANEL;
/// Dialog and window corner radius.
pub const DIALOG: u8 = RADIUS_PANEL;
/// Height of a panel title row (Inspector, Side Panel tabs).
pub const PANEL_HEADER: f32 = 36.;
/// The spacing unit between controls.
pub const GAP: f32 = 8.;
/// Dialog side inset.
pub const INSET: i8 = 16;
/// Height of dialog buttons (primary, secondary, danger).
pub const BUTTON_H: f32 = 30.;
/// Height of one menu row.
pub const MENU_ROW_H: f32 = 24.;

fn shadow() -> egui::Shadow {
    egui::Shadow { offset: [0, 6], blur: 20, spread: 0, color: Color32::from_black_alpha(145) }
}
/// The one raised surface: `panel` fill, 1 px `major` edge, 10 px radius, soft shadow. Dialogs,
/// windows and popovers use it (popovers through [`popover`]).
pub fn surface() -> egui::Frame {
    let p = palette();
    egui::Frame::new().fill(p.panel).stroke(Stroke::new(1., p.major)).corner_radius(DIALOG).shadow(shadow())
}
/// Floating menus and small popovers (lane menu, tool picker, folder menu, hit card, grid
/// options): [`surface`] with the 8 px menu radius and a 6 px inset, as egui's own menus.
pub fn popover() -> egui::Frame {
    surface().corner_radius(POPOVER).inner_margin(6)
}
/// The dim layer behind a modal dialog.
pub fn scrim() -> Color32 {
    palette().canvas.gamma_multiply(0.72)
}
/// Menu rows: 24 px rows, 3 px apart, 8 px side padding, `hover` highlight. Call it first in
/// every menu and popup list so all menus look the same.
pub fn menu(ui: &mut egui::Ui) {
    let p = palette();
    let style = ui.style_mut();
    style.spacing.item_spacing.y = 3.;
    style.spacing.button_padding = egui::vec2(GAP, 4.);
    style.spacing.interact_size.y = MENU_ROW_H;
    style.visuals.widgets.inactive.fg_stroke.color = p.text;
    style.visuals.widgets.hovered.bg_fill = p.hover;
    style.visuals.widgets.hovered.weak_bg_fill = p.hover;
    style.visuals.widgets.hovered.fg_stroke.color = p.text;
}

/// The ink of what is switched off. egui itself fades a switched-off `ui` by half, so there the ink
/// starts as strong as other text. `disabled` on top of that fade would be next to invisible.
pub fn off_ink(ui: &egui::Ui) -> Color32 {
    let p = palette();
    if ui.is_enabled() { p.disabled } else { p.text }
}

/// Builds egui widget visuals from `p` (pure, used by `apply_visuals` and unit tests).
pub fn visuals_for(p: &Palette) -> Visuals {
    let mut visuals = Visuals::dark();
    visuals.override_text_color = Some(p.text);
    visuals.panel_fill = p.panel;
    visuals.window_fill = p.panel;
    visuals.window_corner_radius = CornerRadius::same(DIALOG);
    visuals.menu_corner_radius = CornerRadius::same(POPOVER);
    visuals.window_shadow = shadow();
    visuals.popup_shadow = shadow();
    visuals.extreme_bg_color = p.canvas;
    visuals.faint_bg_color = p.grid;
    visuals.code_bg_color = p.control;
    visuals.window_stroke = Stroke::new(1., p.major);
    visuals.hyperlink_color = p.accent_text();
    visuals.error_fg_color = p.error;
    visuals.warn_fg_color = p.warning;
    visuals.selection.bg_fill = p.selected;
    visuals.selection.stroke = Stroke::new(1.0, p.accent_text_on(p.selected));
    let radius = CONTROL;
    for (w, fill) in [
        (&mut visuals.widgets.noninteractive, p.panel),
        (&mut visuals.widgets.inactive, p.control),
        (&mut visuals.widgets.hovered, p.hover),
        (&mut visuals.widgets.active, p.selected),
        (&mut visuals.widgets.open, p.selected),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.corner_radius = radius;
        w.bg_stroke = Stroke::new(1.0, p.border);
        w.fg_stroke = Stroke::new(1.0, p.text);
    }
    visuals.widgets.inactive.bg_stroke = Stroke::new(1., p.major);
    visuals.widgets.open.bg_stroke = Stroke::new(1., p.accent_text());
    visuals.widgets.active.bg_stroke = Stroke::new(1., p.focus);
    // No widget grows in any state (owner, 2026-12-13): a lit or pressed control keeps its rect.
    for w in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        w.expansion = 0.;
    }
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.secondary);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, p.focus_text());
    visuals
}

/// The widgets' colours, sizes and spacing from the palette in use.
pub fn apply_visuals(ctx: &egui::Context) {
    let visuals = visuals_for(&palette());

    ctx.all_styles_mut(|style| {
        style.visuals = visuals.clone();
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(11.0)),
            (TextStyle::Body, FontId::proportional(13.0)),
            (TextStyle::Button, medium(13.0)),
            (TextStyle::Heading, semibold(15.0)),
            (TextStyle::Monospace, FontId::monospace(12.0)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(GAP, 6.);
        style.spacing.window_margin = egui::Margin::same(12);
        style.spacing.menu_margin = egui::Margin::same(6);
        style.spacing.button_padding = egui::vec2(8.0, 4.0);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_palette_overrides_restore_each_scope() {
        let original = palette();
        let outer = Palette { panel: Color32::RED, ..original };
        let inner = Palette { panel: Color32::BLUE, ..original };
        let ctx = egui::Context::default();
        with_palette(outer, || {
            with_palette(inner, || {
                apply_visuals(&ctx);
                assert_eq!(ctx.global_style().visuals.panel_fill, inner.panel);
            });
            assert_eq!(palette(), outer);
        });
        assert_eq!(palette(), original);
    }

    /// Samples of the values recorded from the original: `volumePalette` in ui/src/editor/helpers.js,
    /// run with Node for every volume 0 to 100 (2026-11-29). Volumes outside 0..=100 clamp, as
    /// `limit` does there.
    #[test]
    fn volume_colours_match_the_js_palette_at_every_volume() {
        const JS: [(i32, [u8; 3]); 9] = [
            (0, [58, 108, 240]),
            (1, [59, 107, 239]),
            (25, [106, 90, 228]),
            (49, [152, 72, 216]),
            (50, [154, 72, 216]),
            (51, [155, 71, 212]),
            (75, [195, 65, 137]),
            (99, [234, 58, 61]),
            (100, [236, 58, 58]),
        ];
        for (volume, [r, g, b]) in JS {
            assert_eq!(volume_colour(volume), Color32::from_rgb(r, g, b), "volume {volume}");
        }
        assert_eq!(volume_colour(-5), volume_colour(0));
        assert_eq!(volume_colour(140), volume_colour(100));
    }
}
