//! dawsu!'s look in egui: the palette and sizes, the fonts (Lato, Roboto Mono), and the colours the
//! timeline draws hits in.

use dawsu_ui::theme::apply_visuals;
pub use dawsu_ui::theme::{
    BUTTON_H, CONTROL, CONTROL_GAP, DARK, DIALOG, GAP, GROUP_GAP, INSET, MENU_ROW_H, MUTED_HIT, PANEL_HEADER, PANEL_PAD, POPOVER, Palette, RADIUS_MARK,
    RADIUS_PANEL, RADIUS_SMALL, SPACE_L, SPACE_M, SPACE_S, SPACE_XS, medium, menu, off_ink, palette, popover, radius_round, scrim, semi_family, semibold,
    set_palette, surface, volume_colour,
};
pub(crate) use dawsu_ui::theme::{visuals_for, with_palette};
use eframe::egui::theme::{DefaultStyle, StyleProvider};
use eframe::egui::widget_style::{CheckboxStyle, StyleArgs, WidgetState};
use eframe::egui::{self, FontData, FontDefinitions, FontFamily, Stroke};
use std::sync::Arc;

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

#[cfg(test)]
mod tests {
    use super::*;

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

    /// Logic Pro for iPad surface hierarchy: jet-black top bar, elevated charcoal toolbar,
    /// mid-dark Base/Difficulty strip, elevated Inspector cards, and deep status bar, with
    /// readable >= 4.5:1 text contrast on every scheme.
    #[test]
    fn logic_pro_surface_hierarchy_separates_bars_and_keeps_readable_contrast() {
        use crate::schemes::{ColorConfig, SCHEMES, contrast32, native_palette};

        // Obsidian keeps its hand-picked chrome (is_obsidian_chrome matches DARK).
        assert_eq!(DARK.top_bar_bg(), egui::Color32::from_rgb(8, 8, 10));

        let avg = |c: egui::Color32| (f32::from(c.r()) + f32::from(c.g()) + f32::from(c.b())) / 3.0;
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
