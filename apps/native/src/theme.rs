//! dawsu!'s look in egui (MAP.md W0-3): the dark palette and sizes from
//! `apps/tauri/ui/src/tokens.css`, the Design C fonts (Lato, Roboto Mono), and the sound-family colours the
//! timeline draws hits in. A test keeps the palette equal to the CSS while both apps exist.

use eframe::egui::theme::{DefaultStyle, StyleProvider};
use eframe::egui::widget_style::{CheckboxStyle, StyleArgs, WidgetState};
use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Visuals};
use std::sync::Arc;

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
    grid_bg: hex(0x0e0e10),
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
        crate::schemes::text_on(hex(0xff87aa), background)
    }

    /// The accent drawn as text on the panel: a dark custom accent is raised to 4.5:1 there.
    /// The fill (`accent`) stays the color the user picked.
    pub fn accent_text(&self) -> Color32 {
        self.accent_text_on(self.panel)
    }

    /// The accent drawn as text on `bg` (an opaque fill such as `selected`), raised to 4.5:1 on it.
    pub fn accent_text_on(&self, bg: Color32) -> Color32 {
        crate::schemes::text_on(self.accent, bg)
    }

    /// The accent as an edge, a mark or a wash. A custom accent close to the panel is raised to 3:1.
    pub fn accent_mark(&self) -> Color32 {
        crate::schemes::lifted(self.accent, self.panel, 3.)
    }

    /// The focus color drawn as text or a focus outline on the panel, raised to 4.5:1 there.
    pub fn focus_text(&self) -> Color32 {
        crate::schemes::text_on(self.focus, self.panel)
    }

    fn is_obsidian_chrome(&self) -> bool {
        self.canvas == DARK.canvas && self.panel == DARK.panel && self.chrome == DARK.chrome
    }

    fn is_dark_ui(&self) -> bool {
        let sum = |c: Color32| u16::from(c.r()) + u16::from(c.g()) + u16::from(c.b());
        sum(self.text) > sum(self.panel)
    }

    /// Top bar (Control Bar / Transport Bar): deep jet black on Obsidian (`#08080a`) so the
    /// elevated charcoal toolbar below reads as a distinct plane.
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

    /// Elevated charcoal toolbar / workspace ribbon (`#1e1e24` on Obsidian, +22..26 RGB above the
    /// jet-black top bar so both bars are unmistakably distinct).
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

/// The palette every part draws with.
pub fn palette() -> Palette {
    SCOPED.get().unwrap_or_else(|| *CURRENT.read().unwrap_or_else(|e| e.into_inner()))
}

thread_local! {
    /// The palette of the screen being drawn, when it has its own (`with_palette`).
    static SCOPED: std::cell::Cell<Option<Palette>> = const { std::cell::Cell::new(None) };
}

/// Runs `draw` with `p` as the palette on this thread. The app's own palette stays as it is.
pub(crate) fn with_palette<R>(p: Palette, draw: impl FnOnce() -> R) -> R {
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

/// A hit diamond's colour from its volume (Yoge, 2026-11-19: hit diamonds keep the volume colours):
/// blue at 0, purple at 50, red at 100. Ported from `volumePalette` in `ui/src/editor/helpers.js`.
pub fn volume_colour(volume: i32) -> Color32 {
    const LEVELS: [[f64; 3]; 3] = [[58.0, 108.0, 240.0], [154.0, 72.0, 216.0], [236.0, 58.0, 58.0]];
    let v = volume.clamp(0, 100);
    let i = usize::from(v >= 50);
    let mix = f64::from(v - 50 * i as i32) / 50.0;
    // JS `Math.trunc`: every channel stays within 0..=255, so the cast only drops the fraction.
    let channel = |c: usize| (LEVELS[i][c] + (LEVELS[i + 1][c] - LEVELS[i][c]) * mix).trunc() as u8;
    Color32::from_rgb(channel(0), channel(1), channel(2))
}

/// A muted hit (`#858585` in the Tauri timeline).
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

// One corner radius (owner, 2026-12-12: the rounding was "all over the place"). Every rounded
// rect in the app takes one of these three; `smoke_tests::one_radius` fails on a literal radius.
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
/// A panel's inner padding.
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
pub fn apply(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    for (name, data) in [
        ("Lato", include_bytes!("../assets/fonts/Lato-Regular.ttf").as_slice()),
        ("Lato Semibold", include_bytes!("../assets/fonts/Lato-Semibold.ttf").as_slice()),
        ("Inter", include_bytes!("../assets/fonts/Inter-Variable.ttf").as_slice()),
        ("Roboto Mono", include_bytes!("../assets/fonts/RobotoMono-Regular.ttf").as_slice()),
    ] {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(data)));
    }
    // Inter provides symbols such as the warning triangle and check mark.
    let mut regular = fonts.families[&FontFamily::Proportional].clone();
    regular.splice(..0, ["Lato".into(), "Inter".into()]);
    fonts.families.insert(FontFamily::Proportional, regular.clone());
    fonts.families.insert(FontFamily::Name("medium".into()), regular.clone());
    regular[0] = "Lato Semibold".into();
    fonts.families.insert(semi_family(), regular);
    fonts.families.entry(FontFamily::Monospace).or_default().splice(..0, ["Roboto Mono".into(), "Inter".into()]);
    ctx.set_fonts(fonts);
    ctx.replace_widget_theme::<CheckboxStyle>(ClearBox);
    apply_visuals(ctx);
}

/// egui frames an empty checkbox like a button: a thin faint edge, and none at all in a menu. The box
/// gets `Palette::outline` instead; the round buttons get the same in `chrome::radio`.
struct ClearBox;

impl StyleProvider<CheckboxStyle> for ClearBox {
    fn style(&mut self, args: &StyleArgs<'_>) -> CheckboxStyle {
        let mut style: CheckboxStyle = DefaultStyle.style(args);
        // The test helper's own light paper keeps its own boxes.
        if !args.style.visuals.dark_mode {
            return style;
        }
        let line = &mut style.checkbox_frame.stroke;
        if matches!(args.state, WidgetState::Inactive | WidgetState::Noninteractive) {
            *line = Stroke::new(1., palette().outline);
        } else if line.width == 0. {
            // A menu row under the mouse is lighter.
            *line = Stroke::new(1., palette().secondary);
        }
        style
    }
}

/// The ink of what is switched off. egui itself fades a switched-off `ui` by half, so there the ink
/// starts as strong as other text. `disabled` on top of that fade would be next to invisible.
pub fn off_ink(ui: &egui::Ui) -> Color32 {
    let p = palette();
    if ui.is_enabled() { p.disabled } else { p.text }
}

/// Builds egui widget visuals from `p` (pure, used by `apply_visuals` and unit tests).
pub(crate) fn visuals_for(p: &Palette) -> Visuals {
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
fn apply_visuals(ctx: &egui::Context) {
    let visuals = visuals_for(&palette());

    ctx.all_styles_mut(|style| {
        style.visuals = visuals.clone();
        // --text-sm 12, --text-md 13, --text-lg 16, --text-xl 20; --space-4/-6/-8.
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

    /// The palette must stay the CSS one while the Tauri app still ships (ADR-003).
    #[test]
    fn the_palette_equals_tokens_css() {
        let css = include_str!("cases/tokens.css");
        let token = |name: &str| -> Color32 {
            let at = css.find(&format!("--dark-{name}:")).unwrap_or_else(|| panic!("--dark-{name} missing"));
            let value = css[at..].split(':').nth(1).unwrap().trim_start();
            let hex_text = value.trim_start_matches('#').get(..6).unwrap();
            hex(u32::from_str_radix(hex_text, 16).unwrap())
        };
        let p = &DARK;
        for (name, colour) in [
            ("canvas", p.canvas),
            ("panel", p.panel),
            ("chrome", p.chrome),
            ("control", p.control),
            ("hover", p.hover),
            ("selected", p.selected),
            ("border", p.border),
            ("grid", p.grid),
            ("major", p.major),
            ("text", p.text),
            ("secondary", p.secondary),
            ("muted", p.muted),
            ("disabled", p.disabled),
            ("accent", p.accent),
            ("accentink", p.accent_ink),
            ("focus", p.focus),
            ("play", p.play),
            ("error", p.error),
            ("warning", p.warning),
            ("kick", p.kick),
            ("hat", p.hat),
            ("percussion", p.percussion),
            ("clap", p.clap),
            ("teal", p.teal),
        ] {
            assert_eq!(colour, token(name), "--dark-{name}");
        }
    }

    /// A dark custom accent still reads as text: on the panel, on the selected fill, and as the
    /// focus color, for every scheme and brightness 0.05 to 1.0 (R-UX-ACCENT-TEXT).
    #[test]
    fn a_dark_custom_accent_gives_readable_accent_text() {
        use crate::schemes::{ColorConfig, Hsb, SCHEMES, contrast32, native_palette};
        for (scheme, _, _) in SCHEMES {
            for b in [0.05, 0.1, 0.2, 0.35, 0.5, 0.6, 0.8, 1.0] {
                for h in [0.0, 120.0, 220.0, 280.0] {
                    let mut config = ColorConfig { scheme: scheme.into(), ..ColorConfig::default() };
                    config.rows.insert("accent".into(), Hsb { h, s: 0.9, b });
                    let p = native_palette(&config);
                    let text = p.accent_text();
                    assert!(contrast32(text, p.panel) >= 4.5, "{scheme} h={h} b={b}: accent text {text:?} on panel {:?}", p.panel);
                    // Every opaque fill accent text is drawn on across the screens.
                    for (fill_name, fill) in [("canvas", p.canvas), ("chrome", p.chrome), ("control", p.control), ("hover", p.hover), ("selected", p.selected)]
                    {
                        let on_fill = p.accent_text_on(fill);
                        assert!(contrast32(on_fill, fill) >= 4.5, "{scheme} h={h} b={b}: accent text {on_fill:?} on {fill_name} {fill:?}");
                        let focus_on = crate::schemes::text_on(p.focus, fill);
                        assert!(contrast32(focus_on, fill) >= 4.5, "{scheme} h={h} b={b}: focus {focus_on:?} on {fill_name} {fill:?}");
                    }
                    let focus = p.focus_text();
                    assert!(contrast32(focus, p.panel) >= 4.5, "{scheme} h={h} b={b}: focus {focus:?} on panel {:?}", p.panel);
                    assert_eq!(visuals_for(&p).hyperlink_color, text, "{scheme} b={b}: links use the accent text");
                }
            }
        }
        // Obsidian's own accent already reads, so it is drawn unchanged.
        assert_eq!(DARK.accent_text(), DARK.accent);
        assert_eq!(DARK.focus_text(), DARK.focus);
    }

    /// Recorded from the original: `volumePalette` in ui/src/editor/helpers.js, run with Node for
    /// every volume 0 to 100 (2026-11-29). Volumes outside 0..=100 clamp, as `limit` does there.
    #[test]
    fn volume_colours_match_the_js_palette_at_every_volume() {
        const JS: [[u8; 3]; 101] = [
            [58, 108, 240],
            [59, 107, 239],
            [61, 106, 239],
            [63, 105, 238],
            [65, 105, 238],
            [67, 104, 237],
            [69, 103, 237],
            [71, 102, 236],
            [73, 102, 236],
            [75, 101, 235],
            [77, 100, 235],
            [79, 100, 234],
            [81, 99, 234],
            [82, 98, 233],
            [84, 97, 233],
            [86, 97, 232],
            [88, 96, 232],
            [90, 95, 231],
            [92, 95, 231],
            [94, 94, 230],
            [96, 93, 230],
            [98, 92, 229],
            [100, 92, 229],
            [102, 91, 228],
            [104, 90, 228],
            [106, 90, 228],
            [107, 89, 227],
            [109, 88, 227],
            [111, 87, 226],
            [113, 87, 226],
            [115, 86, 225],
            [117, 85, 225],
            [119, 84, 224],
            [121, 84, 224],
            [123, 83, 223],
            [125, 82, 223],
            [127, 82, 222],
            [129, 81, 222],
            [130, 80, 221],
            [132, 79, 221],
            [134, 79, 220],
            [136, 78, 220],
            [138, 77, 219],
            [140, 77, 219],
            [142, 76, 218],
            [144, 75, 218],
            [146, 74, 217],
            [148, 74, 217],
            [150, 73, 216],
            [152, 72, 216],
            [154, 72, 216],
            [155, 71, 212],
            [157, 71, 209],
            [158, 71, 206],
            [160, 70, 203],
            [162, 70, 200],
            [163, 70, 197],
            [165, 70, 193],
            [167, 69, 190],
            [168, 69, 187],
            [170, 69, 184],
            [172, 68, 181],
            [173, 68, 178],
            [175, 68, 174],
            [176, 68, 171],
            [178, 67, 168],
            [180, 67, 165],
            [181, 67, 162],
            [183, 66, 159],
            [185, 66, 155],
            [186, 66, 152],
            [188, 66, 149],
            [190, 65, 146],
            [191, 65, 143],
            [193, 65, 140],
            [195, 65, 137],
            [196, 64, 133],
            [198, 64, 130],
            [199, 64, 127],
            [201, 63, 124],
            [203, 63, 121],
            [204, 63, 118],
            [206, 63, 114],
            [208, 62, 111],
            [209, 62, 108],
            [211, 62, 105],
            [213, 61, 102],
            [214, 61, 99],
            [216, 61, 95],
            [217, 61, 92],
            [219, 60, 89],
            [221, 60, 86],
            [222, 60, 83],
            [224, 59, 80],
            [226, 59, 76],
            [227, 59, 73],
            [229, 59, 70],
            [231, 58, 67],
            [232, 58, 64],
            [234, 58, 61],
            [236, 58, 58],
        ];
        for (volume, [r, g, b]) in JS.into_iter().enumerate() {
            assert_eq!(volume_colour(volume as i32), Color32::from_rgb(r, g, b), "volume {volume}");
        }
        assert_eq!(volume_colour(-5), volume_colour(0));
        assert_eq!(volume_colour(140), volume_colour(100));
    }

    /// Logic Pro for iPad surface hierarchy: jet-black top bar, elevated charcoal toolbar,
    /// mid-dark Base/Difficulty strip, elevated Inspector cards, and deep status bar, with
    /// readable >= 4.5:1 text contrast on every scheme.
    #[test]
    fn logic_pro_surface_hierarchy_separates_bars_and_keeps_readable_contrast() {
        use crate::schemes::{ColorConfig, SCHEMES, contrast32, native_palette};

        assert_eq!(DARK.top_bar_bg(), hex(0x08080a));
        assert_eq!(DARK.bar_divider(), hex(0x2c2c32));
        assert_eq!(DARK.toolbar_bg(), hex(0x1e1e24));
        assert_eq!(DARK.toolbar_border(), hex(0x303038));
        assert_eq!(DARK.strip_bg(), hex(0x141418));
        assert_eq!(DARK.strip_border(), hex(0x28282f));
        assert_eq!(DARK.inspector_card_bg(), hex(0x1f1f25));
        assert_eq!(DARK.inspector_card_border(), hex(0x2c2c34));
        assert_eq!(DARK.status_bar_bg(), hex(0x0c0c0f));
        assert_eq!(DARK.status_bar_border(), hex(0x2a2a32));

        let avg = |c: Color32| (f32::from(c.r()) + f32::from(c.g()) + f32::from(c.b())) / 3.0;
        assert!(avg(DARK.toolbar_bg()) - avg(DARK.top_bar_bg()) >= 22.0, "toolbar must sit clearly above jet-black top bar");
        assert!(avg(DARK.strip_bg()) > avg(DARK.canvas) && avg(DARK.strip_bg()) < avg(DARK.toolbar_bg()), "strip sits between canvas and toolbar");
        assert!(avg(DARK.status_bar_bg()) < avg(DARK.panel), "status bar sits deeper than side panels");

        for (scheme, _, _) in SCHEMES {
            let p = native_palette(&ColorConfig { scheme: scheme.into(), ..ColorConfig::default() });
            assert!(
                avg(p.toolbar_bg()) - avg(p.top_bar_bg()) >= 16.0,
                "{scheme}: toolbar {:?} must clearly separate from top bar {:?}",
                p.toolbar_bg(),
                p.top_bar_bg()
            );
            for (name, bg) in [
                ("top_bar", p.top_bar_bg()),
                ("toolbar", p.toolbar_bg()),
                ("strip", p.strip_bg()),
                ("inspector_card", p.inspector_card_bg()),
                ("status_bar", p.status_bar_bg()),
            ] {
                assert!(contrast32(p.text, bg) >= 4.5, "{scheme} {name}: text {:?} on {bg:?} must read at >= 4.5:1", p.text);
            }
        }
    }
}
