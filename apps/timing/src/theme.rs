use eframe::egui::{self, Color32 as C, FontFamily, FontId, RichText, Stroke, TextStyle, Ui, vec2};
mod icons;
pub use icons::{Symbol, icon_button};

// Obsidian defaults. The editor theme depends on its scheme registry, which
// is deliberately absent from the standalone application.
const fn hex(rgb: u32) -> C {
    C::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}
pub const BG: C = hex(0x0e0e10);
pub const PANEL: C = hex(0x151517);
pub const CARD: C = hex(0x1f1f25);
pub const EDGE: C = hex(0x2c2c34);
pub const TOP: C = hex(0x08080a);
pub const TOP_EDGE: C = hex(0x2c2c32);
pub const TOOLBAR: C = hex(0x1e1e24);
pub const TOOLBAR_EDGE: C = hex(0x303038);
pub const STATUS: C = hex(0x0c0c0f);
pub const STATUS_EDGE: C = hex(0x2a2a32);
pub const INK: C = hex(0xf5f5f7);
pub const DIM: C = hex(0x98989f);
pub const CYAN: C = hex(0x5ac8fa);
pub const VIOLET: C = hex(0x9c9cfc);
pub const TEAL: C = hex(0x4fd8d0);
/// Color of a grid tick after reducing its position within the beat.
pub fn tick_color(denominator: u8) -> C {
    match denominator {
        1 => C::WHITE,
        2 => hex(0xff5058),
        3 => hex(0xe16aff),
        4 => hex(0x529aff),
        6 => hex(0xb97cda),
        5 | 7..=9 => hex(0xffe34c),
        _ => hex(0xababba),
    }
}
pub const BASS: C = hex(0xff975e);
pub const BODY: C = hex(0xf389c7);
pub const BRIGHT: C = hex(0xffe491);

pub fn accent_color(level: u8) -> C {
    match level {
        1 => CYAN,
        2 => TEAL,
        3 => VIOLET,
        4 => BRIGHT,
        _ => DIM,
    }
}

pub fn hit_diamond(p: &egui::Painter, center: egui::Pos2, radius: f32, fill: C, stroke: Stroke) {
    let x = vec2(radius, 0.);
    let y = vec2(0., radius);
    p.add(egui::Shape::convex_polygon(vec![center - y, center + x, center + y, center - x], fill, stroke));
}

pub fn accent_motif(p: &egui::Painter, center: egui::Pos2, scale: f32) {
    for (x, y, level) in [(-6., -4., 4), (0., 4., 2), (6., -1., 3)] {
        hit_diamond(p, center + vec2(x, y) * scale, 3.8 * scale, accent_color(level), Stroke::NONE);
    }
}

pub fn hit_color(band: dawsu_timing_session::AttackBand) -> C {
    use dawsu_timing_session::AttackBand;
    match band {
        AttackBand::Low => BASS,
        AttackBand::Mid => BODY,
        AttackBand::High => BRIGHT,
    }
}
pub const RED: C = hex(0xff453a);
pub const AMBER: C = hex(0xffd60a);
pub const PLAY: C = hex(0x34c759);
pub const ACCENT_INK: C = TOP;
pub const MAJOR: C = hex(0x34343a);
pub const BORDER: C = hex(0x2b2b30);
const GRID: C = hex(0x1a1a1d);
const CONTROL: C = hex(0x242428);
const HOVER: C = hex(0x303036);
pub(crate) const SELECTED: C = hex(0x3a3a41);
const FOCUS: C = hex(0x8ee0ff);
const SECONDARY: C = hex(0xc7c7cc);
pub const RADIUS_SMALL: u8 = 6;
pub const RADIUS_PANEL: u8 = 8;
pub const RADIUS_MARK: u8 = 2;
pub const GAP: f32 = 8.;
pub const BUTTON_H: f32 = 30.;

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}
pub fn icon() -> egui::IconData {
    let mut rgba = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64 {
        for x in 0..64 {
            let height = [0, 7, 17, 10, 23, 14, 6, 0][x / 8];
            let color = if (30..34).contains(&x) {
                RED
            } else if x % 8 < 5 && (32 - height..32 + height).contains(&y) {
                CYAN
            } else {
                BG
            };
            rgba.extend(color.to_array());
        }
    }
    egui::IconData { rgba, width: 64, height: 64 }
}

pub fn apply(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (name, bytes) in [
        ("Lato", include_bytes!("../../native/assets/fonts/Lato-Regular.ttf").as_slice()),
        ("Lato Semibold", include_bytes!("../../native/assets/fonts/Lato-Semibold.ttf").as_slice()),
        ("Inter", include_bytes!("../../native/assets/fonts/Inter-Variable.ttf").as_slice()),
        ("Roboto Mono", include_bytes!("../../native/assets/fonts/RobotoMono-Regular.ttf").as_slice()),
    ] {
        fonts.font_data.insert(name.into(), egui::FontData::from_static(bytes).into());
    }
    let mut regular = fonts.families[&FontFamily::Proportional].clone();
    regular.splice(..0, ["Lato".into(), "Inter".into()]);
    fonts.families.insert(FontFamily::Proportional, regular.clone());
    let medium = FontFamily::Name("medium".into());
    fonts.families.insert(medium.clone(), regular.clone());
    regular[0] = "Lato Semibold".into();
    fonts.families.insert(FontFamily::Name("semibold".into()), regular);
    fonts.families.entry(FontFamily::Monospace).or_default().splice(..0, ["Roboto Mono".into(), "Inter".into()]);
    ctx.set_fonts(fonts);
    // Native eframe tries its system font provider first. Unavailable glyphs
    // should display a box without changing the underlying song metadata.
    ctx.set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    // kittest installs Panic after context setup and has no system provider.
    #[cfg(test)]
    ctx.on_begin_pass(
        "Timing metadata fonts",
        std::sync::Arc::new(|ui| {
            ui.ctx().set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
        }),
    );
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = vec2(GAP, 6.);
        s.spacing.window_margin = egui::Margin::same(12);
        s.spacing.menu_margin = egui::Margin::same(6);
        s.spacing.button_padding = vec2(8., 4.);
        s.spacing.slider_width = 76.;
        s.text_styles = [
            (TextStyle::Small, FontId::proportional(11.)),
            (TextStyle::Body, FontId::proportional(13.)),
            (TextStyle::Button, FontId::new(13., medium.clone())),
            (TextStyle::Heading, semibold(15.)),
            (TextStyle::Monospace, FontId::monospace(12.)),
        ]
        .into();
        s.visuals = egui::Visuals::dark();
        let v = &mut s.visuals;
        v.override_text_color = Some(INK);
        v.panel_fill = PANEL;
        v.window_fill = PANEL;
        v.window_corner_radius = RADIUS_PANEL.into();
        v.menu_corner_radius = RADIUS_PANEL.into();
        v.window_shadow = egui::Shadow { offset: [0, 6], blur: 20, spread: 0, color: C::from_black_alpha(145) };
        v.popup_shadow = v.window_shadow;
        v.window_stroke = Stroke::new(1., MAJOR);
        v.extreme_bg_color = BG;
        v.faint_bg_color = GRID;
        v.code_bg_color = CONTROL;
        v.hyperlink_color = CYAN;
        v.error_fg_color = RED;
        v.warn_fg_color = AMBER;
        v.selection.bg_fill = SELECTED;
        v.selection.stroke = Stroke::new(1., CYAN);
        for (w, fill, edge) in [
            (&mut v.widgets.noninteractive, PANEL, BORDER),
            (&mut v.widgets.inactive, CONTROL, MAJOR),
            (&mut v.widgets.hovered, HOVER, FOCUS),
            (&mut v.widgets.active, SELECTED, FOCUS),
            (&mut v.widgets.open, SELECTED, CYAN),
        ] {
            w.expansion = 0.;
            w.corner_radius = RADIUS_SMALL.into();
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1., edge);
            w.fg_stroke = Stroke::new(1., INK);
        }
        v.widgets.noninteractive.fg_stroke.color = SECONDARY;
    });
}

pub fn modal(id: egui::Id) -> egui::Modal {
    egui::Modal::new(id).backdrop_color(BG.gamma_multiply(0.72))
}

pub fn toggle(label: &'static str, on: bool) -> egui::Button<'static> {
    if on {
        egui::Button::new(RichText::new(label).color(CYAN)).selected(true).fill(hex(0x183441)).stroke(Stroke::new(1., CYAN))
    } else {
        egui::Button::new(label).selected(false)
    }
}

fn off_look(ui: &mut Ui) {
    let inactive = &mut ui.visuals_mut().widgets.inactive;
    inactive.weak_bg_fill = C::TRANSPARENT;
    inactive.bg_stroke.color = SELECTED;
}

pub fn add_enabled(ui: &mut Ui, enabled: bool, widget: impl egui::Widget) -> egui::Response {
    if enabled {
        return ui.add(widget);
    }
    let old = ui.visuals().widgets.inactive;
    off_look(ui);
    let response = ui.add_enabled(false, widget);
    ui.visuals_mut().widgets.inactive = old;
    response
}

pub fn enabled_ui<R>(ui: &mut Ui, enabled: bool, body: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    ui.add_enabled_ui(enabled, |ui| {
        if !enabled {
            off_look(ui);
        }
        body(ui)
    })
}

pub fn primary(ui: &mut Ui, label: &str) -> egui::Response {
    let enabled = ui.is_enabled();
    let ink = if enabled { ACCENT_INK } else { INK };
    let text = ui.painter().layout_no_wrap(label.to_owned(), semibold(12.), ink);
    let size = vec2((text.size().x + 24.).max(64.), BUTTON_H);
    let (rect, response) = ui.allocate_exact_size(size, if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    if enabled {
        ui.painter().rect_filled(rect, RADIUS_SMALL, if response.hovered() { FOCUS } else { CYAN });
    } else {
        ui.painter().rect_stroke(rect, RADIUS_SMALL, (1., SELECTED), egui::StrokeKind::Inside);
    }
    ui.painter().galley(rect.center() - text.size() * 0.5, text, ink);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    response
}
pub fn clock(ms: f64) -> String {
    let t = ms.abs().round() as u64;
    format!("{}{:02}:{:02}.{:03}", if ms < 0. { "-" } else { "" }, t / 60000, t / 1000 % 60, t % 1000)
}

#[test]
fn international_names_render_in_every_family_without_system_fonts() {
    let mut h = egui_kittest::Harness::builder().with_context_setup(apply).build_ui_state(
        |ui, name: &mut String| {
            for family in [FontFamily::Proportional, FontFamily::Monospace, FontFamily::Name("medium".into()), FontFamily::Name("semibold".into())] {
                let label = ui.label(format!("{family:?}"));
                ui.add(egui::TextEdit::singleline(name).font(FontId::new(14., family))).labelled_by(label.id);
            }
        },
        String::from("長い曲名 [어려움].osu"),
    );
    h.run();
    assert_eq!(h.state(), "長い曲名 [어려움].osu");
}

#[test]
fn obsidian_matches_native_defaults() {
    let native = include_str!("../../native/src/theme.rs");
    let dark = native.split_once("pub const DARK: Palette = Palette {").unwrap().1.split_once("};").unwrap().0;
    for (field, color) in [
        ("canvas", BG),
        ("panel", PANEL),
        ("control", CONTROL),
        ("hover", HOVER),
        ("selected", SELECTED),
        ("border", BORDER),
        ("major", MAJOR),
        ("grid", GRID),
        ("text", INK),
        ("secondary", SECONDARY),
        ("muted", DIM),
        ("focus", FOCUS),
        ("accent", CYAN),
        ("accent_ink", ACCENT_INK),
        ("play", PLAY),
        ("error", RED),
        ("warning", AMBER),
    ] {
        assert!(dark.contains(&format!("{field}: hex(0x{:02x}{:02x}{:02x})", color.r(), color.g(), color.b())), "{field}");
    }
    for (method, color) in [
        ("top_bar_bg", TOP),
        ("bar_divider", TOP_EDGE),
        ("toolbar_bg", TOOLBAR),
        ("toolbar_border", TOOLBAR_EDGE),
        ("inspector_card_bg", CARD),
        ("inspector_card_border", EDGE),
        ("status_bar_bg", STATUS),
        ("status_bar_border", STATUS_EDGE),
    ] {
        let body = native.split_once(&format!("pub fn {method}(")).unwrap().1.split_once("else").unwrap().0;
        assert!(body.contains(&format!("hex(0x{:02x}{:02x}{:02x})", color.r(), color.g(), color.b())), "{method}");
    }
    for (field, radius) in [("SMALL", RADIUS_SMALL), ("PANEL", RADIUS_PANEL), ("MARK", RADIUS_MARK)] {
        assert!(native.contains(&format!("const RADIUS_{field}: u8 = {radius};")), "{field}");
    }
    for (name, value) in [("GAP", GAP), ("BUTTON_H", BUTTON_H)] {
        assert!(native.contains(&format!("const {name}: f32 = {value}.;")), "{name}");
    }
}
pub fn pulse(p: &egui::Painter, center: egui::Pos2, scale: f32) {
    for (i, h) in [3., 7., 4., 11., 6., 8., 3.].into_iter().enumerate() {
        let c = center + vec2((i as f32 - 3.) * 3.4 * scale, 0.);
        let ink = match i {
            0..=2 => VIOLET,
            3 => RED,
            _ => CYAN,
        };
        p.rect_filled(egui::Rect::from_center_size(c, vec2(2.2, 2. * h) * scale), RADIUS_MARK, ink);
    }
}
