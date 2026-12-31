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
#[path = "../../../tests/apps/gui/unit/theme.rs"]
mod tests;
