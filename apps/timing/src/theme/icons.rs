use super::*;

// Keep the shared control signature consistent across the transport, inspector and dialogs.
#[allow(clippy::too_many_arguments)]
pub fn icon_button(
    ui: &mut Ui,
    glyph: Symbol,
    label: &str,
    tip: &str,
    enabled: bool,
    selected: bool,
    show_text: bool,
    width: f32,
    height: f32,
) -> egui::Response {
    let bright = matches!(glyph, Symbol::Export | Symbol::Next) && enabled && ui.is_enabled();
    let mut button = egui::Button::new("").min_size(vec2(width, height));
    if matches!(glyph, Symbol::Click | Symbol::Eye | Symbol::Lock | Symbol::Unlock | Symbol::Magnet | Symbol::OneBeat | Symbol::Section) || selected {
        button = button.selected(selected);
    }
    if bright {
        button = button.fill(CYAN);
    } else if selected {
        button = button.fill(hex(0x183441)).stroke(Stroke::new(1., CYAN));
    }
    let response = ui.add_enabled(enabled, button).accessible_name(label);
    let p = ui.painter();
    let ink = if !response.enabled() {
        DIM
    } else if bright {
        TOP
    } else if selected || matches!(glyph, Symbol::ReTime) {
        CYAN
    } else {
        INK
    };
    if response.has_focus() || (bright && response.hovered()) {
        p.rect_stroke(response.rect, RADIUS_SMALL, (1.5, FOCUS), egui::StrokeKind::Inside);
    }
    glyph.paint(p, response.rect.center(), label, height, ink, show_text);
    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip).on_disabled_hover_text(tip)
}

#[derive(Clone, Copy)]
pub enum Symbol {
    File,
    Folder,
    Play,
    Pause,
    Start,
    Stop,
    Loop,
    Open,
    Undo,
    Redo,
    Copy,
    ReTime,
    Export,
    Click,
    Accents,
    Sounds,
    Tap,
    Downbeat,
    ZoomOut,
    ZoomIn,
    Fit,
    Follow,
    Confirm,
    Lock,
    Unlock,
    Split,
    Delete,
    Earlier,
    Later,
    Worst,
    Next,
    Clear,
    Ear,
    Eye,
    WaveZoom,
    Left,
    Right,
    Lower,
    Raise,
    Magnet,
    OneBeat,
    Section,
}

impl Symbol {
    pub fn button(self, ui: &mut Ui, label: &str, width: f32, height: f32, fill: C, show_label: bool) -> egui::Response {
        let (r, response) = ui.allocate_exact_size(vec2(width, height), egui::Sense::click());
        response.widget_info(|| {
            if matches!(self, Self::Loop) {
                egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), fill == SELECTED, label)
            } else {
                egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label)
            }
        });
        let p = ui.painter();
        let bright = fill == CYAN || fill == PLAY;
        let ink = if bright {
            TOP
        } else if fill == SELECTED {
            CYAN
        } else {
            INK
        };
        let hot = response.hovered() || response.has_focus();
        let bg = if response.is_pointer_button_down_on() {
            fill.gamma_multiply(0.76)
        } else if hot {
            fill.lerp_to_gamma(C::WHITE, 0.12)
        } else {
            fill
        };
        p.rect_filled(r, RADIUS_SMALL, bg);
        if response.has_focus() || (hot && !bright) {
            p.rect_stroke(r, RADIUS_SMALL, (1., FOCUS), egui::StrokeKind::Inside);
        }
        self.paint(p, r.center(), label, height, ink, show_label);
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    fn paint(self, p: &egui::Painter, mut center: egui::Pos2, label: &str, height: f32, ink: C, show_label: bool) {
        if show_label {
            let text = p.layout_no_wrap(label.to_owned(), semibold(if height > 32. { 15. } else { 13. }), ink);
            center.x -= (text.size().x + 8.) / 2.;
            p.galley(center + vec2(15., -text.size().y / 2.), text, ink);
        }
        let pt = |(x, y)| center + vec2(x, y);
        let path = |points: &[(f32, f32)]| p.add(egui::Shape::line(points.iter().copied().map(pt).collect(), Stroke::new(1.6, ink)));
        match self {
            Self::Accents => accent_motif(p, center, 1.),
            Self::Sounds => {
                path(&[(-1., -6.), (-5., -2.5), (-8., -2.5), (-8., 2.5), (-5., 2.5), (-1., 6.), (-1., -6.)]);
                path(&[(2., -3.), (3.3, -1.6), (3.7, 0.), (3.3, 1.6), (2., 3.)]);
                path(&[(4.8, -5.8), (6.6, -3.4), (7.4, 0.), (6.6, 3.4), (4.8, 5.8)]);
            }
            Self::WaveZoom => {
                path(&[(-8., 0.), (-6., 0.), (-4., -4.), (-2., 5.), (0., -7.), (2., 2.), (4., -2.), (6., 0.), (8., 0.)]);
                path(&[(-8., -3.), (-8., -7.), (-4., -7.)]);
                path(&[(4., 7.), (8., 7.), (8., 3.)]);
            }
            Self::Left | Self::Right | Self::Lower | Self::Raise => {
                let (x, y) = match self {
                    Self::Left => (-1., 0.),
                    Self::Right => (1., 0.),
                    Self::Lower => (0., 1.),
                    _ => (0., -1.),
                };
                path(&[(-6. * x, -6. * y), (6. * x, 6. * y)]);
                path(&[(x - 5. * y, y + 5. * x), (6. * x, 6. * y), (x + 5. * y, y - 5. * x)]);
            }
            Self::Magnet => {
                path(&[
                    (-6., -6.),
                    (-6., 1.),
                    (-5., 4.),
                    (-3., 6.),
                    (0., 7.),
                    (3., 6.),
                    (5., 4.),
                    (6., 1.),
                    (6., -6.),
                    (2., -6.),
                    (2., 1.),
                    (1., 2.5),
                    (-1., 2.5),
                    (-2., 1.),
                    (-2., -6.),
                    (-6., -6.),
                ]);
                for x in [-4., 4.] {
                    path(&[(x - 2., -2.), (x + 2., -2.)]);
                }
            }
            Self::OneBeat => {
                for x in [-7., 7.] {
                    path(&[(x, -5.), (x, 5.)]);
                }
                path(&[(0., -7.), (0., 7.)]);
                path(&[(-2., -2.), (-4., 0.), (-2., 2.)]);
                path(&[(2., -2.), (4., 0.), (2., 2.)]);
            }
            Self::Section => {
                for x in [-5., 0., 5.] {
                    path(&[(x, -1.), (x, 6.)]);
                }
                path(&[(-6., -5.), (6., -5.), (3.5, -7.5)]);
                path(&[(6., -5.), (3.5, -2.5)]);
            }
            Self::Play | Self::Start => {
                let d = if matches!(self, Self::Start) { -1. } else { 1. };
                p.add(egui::Shape::convex_polygon(vec![pt((-4. * d, -6.)), pt((6. * d, 0.)), pt((-4. * d, 6.))], ink, Stroke::NONE));
                if d < 0. {
                    path(&[(-6., -6.), (-6., 6.)]);
                }
            }
            Self::Pause => {
                for x in [-3., 3.] {
                    p.rect_filled(egui::Rect::from_center_size(pt((x, 0.)), vec2(3.5, 12.)), 1, ink);
                }
            }
            Self::Stop => {
                p.rect_filled(egui::Rect::from_center_size(center, vec2(11., 11.)), 2, ink);
            }
            Self::Loop => {
                for s in [-1., 1.] {
                    path(&[(-7. * s, -s), (-7. * s, -3. * s), (-5. * s, -5. * s), (5. * s, -5. * s), (2. * s, -8. * s)]);
                    path(&[(5. * s, -5. * s), (2. * s, -2. * s)]);
                }
            }
            Self::File => {
                path(&[(-5., -7.), (1., -7.), (5., -3.), (5., 7.), (-5., 7.), (-5., -7.)]);
                path(&[(1., -7.), (1., -3.), (5., -3.)]);
                path(&[(-2., 1.), (2., 1.)]);
                path(&[(-2., 4.), (1., 4.)]);
            }
            Self::Folder => {
                path(&[(-7., -6.), (-2., -6.), (0., -4.), (7., -4.), (7., 6.), (-7., 6.), (-7., -6.)]);
                path(&[(-7., -1.), (7., -1.)]);
            }
            Self::Open => {
                path(&[(-7., 5.), (-7., -5.), (-2., -5.), (0., -3.), (5., -3.), (5., -1.)]);
                path(&[(-7., 5.), (-4., -1.), (8., -1.), (5., 5.), (-7., 5.)]);
            }
            Self::Undo | Self::Redo => {
                let d = if matches!(self, Self::Undo) { 1. } else { -1. };
                path(&[(-3. * d, -7.), (-7. * d, -3.), (-3. * d, 1.)]);
                path(&[(-7. * d, -3.), (2. * d, -3.), (5. * d, -2.), (6.5 * d, 0.), (6.5 * d, 3.), (5. * d, 5.), (2. * d, 6.), (-d, 6.)]);
            }
            Self::Copy => {
                path(&[(-4., 3.), (-6., 3.), (-6., -7.), (2., -7.), (2., -5.)]);
                p.rect_stroke(egui::Rect::from_min_max(pt((-2., -3.)), pt((6., 7.))), 2, (1.6, ink), egui::StrokeKind::Middle);
                for y in [0., 3.] {
                    path(&[(0.5, y), (3.5, y)]);
                }
            }
            Self::ReTime => {
                p.circle_stroke(pt((2., 1.)), 5.5, (1.6, ink));
                path(&[(2., -2.), (2., 1.), (4., 2.)]);
                path(&[(-7., -5.), (-3., -5.)]);
                path(&[(-8., -1.), (-6., -1.)]);
                path(&[(-7., 3.), (-6., 3.)]);
            }
            Self::Export => {
                path(&[(-6., 1.), (-6., 6.), (6., 6.), (6., 1.)]);
                path(&[(-4., -3.), (0., -7.), (4., -3.)]);
                path(&[(0., -7.), (0., 2.)]);
            }
            Self::Click => {
                path(&[(-6., 6.), (-2., -7.), (1., -7.), (5., 6.), (-6., 6.)]);
                path(&[(-4., 3.), (4., 3.)]);
                path(&[(-1., 3.), (6., -6.)]);
                p.circle_filled(pt((4., -3.5)), 1.6, ink);
            }
            Self::Tap => {
                path(&[(-6., -2.), (-5., -5.), (-2., -7.), (1., -7.), (4., -5.), (5., -2.)]);
                path(&[(-2., 6.), (-6., 2.), (-5., 1.), (-2., 2.), (-2., -2.), (-1., -3.5), (0.5, -3.), (1., 0.), (5., 1.), (6., 3.), (5., 6.)]);
            }
            Self::Downbeat => {
                path(&[(-6., 7.), (-6., -6.), (5., -6.), (2., -3.), (5., 0.), (-6., 0.)]);
                path(&[(-2., 4.), (6., 4.)]);
            }
            Self::ZoomOut | Self::ZoomIn => {
                p.circle_stroke(pt((-1.5, -1.5)), 5.3, (1.6, ink));
                path(&[(2.5, 2.5), (7., 7.)]);
                path(&[(-4., -1.5), (1., -1.5)]);
                if matches!(self, Self::ZoomIn) {
                    path(&[(-1.5, -4.), (-1.5, 1.)]);
                }
            }
            Self::Fit => {
                for d in [-1., 1.] {
                    path(&[(4. * d, -5.), (7. * d, -5.), (7. * d, 5.), (4. * d, 5.)]);
                    path(&[(3. * d, -1.), (3. * d, 1.)]);
                }
                path(&[(0., -4.), (0., 4.)]);
            }
            Self::Follow => {
                path(&[(-7., -4.), (-3., 0.), (-7., 4.)]);
                path(&[(-2., -4.), (2., 0.), (-2., 4.)]);
                path(&[(5., -6.), (5., 6.)]);
                p.circle_filled(pt((5., -6.)), 1.6, ink);
            }
            Self::Confirm => {
                path(&[(-6., 0.), (-2., 4.), (6., -5.)]);
            }
            Self::Lock | Self::Unlock => {
                let d = if matches!(self, Self::Lock) { 3.5 } else { 6. };
                path(&[(-3.5, -1.), (-3.5, -4.), (-2., -6.5), (0., -7.), (2., -6.5), (d, -4.)]);
                if matches!(self, Self::Lock) {
                    path(&[(d, -4.), (d, -1.)]);
                }
                p.rect_stroke(egui::Rect::from_min_max(pt((-5.5, -1.)), pt((5.5, 7.))), 2, (1.6, ink), egui::StrokeKind::Middle);
                path(&[(0., 2.), (0., 4.)]);
            }
            Self::Split => {
                path(&[(0., -7.), (0., 7.)]);
                for d in [-1., 1.] {
                    path(&[(3. * d, 0.), (7. * d, 0.)]);
                    path(&[(5. * d, -2.), (7. * d, 0.), (5. * d, 2.)]);
                }
            }
            Self::Delete => {
                path(&[(-6., -4.), (6., -4.)]);
                path(&[(-2., -6.5), (2., -6.5)]);
                path(&[(-4.5, -2.), (-4., 6.), (4., 6.), (4.5, -2.)]);
                for x in [-1.5, 1.5] {
                    path(&[(x, -1.), (x, 3.)]);
                }
            }
            Self::Earlier | Self::Later => {
                let d = if matches!(self, Self::Earlier) { -1. } else { 1. };
                path(&[(-6. * d, 0.), (5. * d, 0.)]);
                path(&[(d, -4.), (5. * d, 0.), (d, 4.)]);
                path(&[(7. * d, -6.), (7. * d, 6.)]);
            }
            Self::Worst => {
                path(&[(-7., 6.), (0., -7.), (7., 6.), (-7., 6.)]);
                path(&[(0., -2.), (0., 1.)]);
                p.circle_filled(pt((0., 3.5)), 0.9, ink);
            }
            Self::Next => {
                path(&[(-6., 0.), (6., 0.)]);
                path(&[(1., -5.), (6., 0.), (1., 5.)]);
            }
            Self::Clear => {
                path(&[(-4., -5.), (7., -5.), (7., 5.), (-4., 5.), (-8., 0.), (-4., -5.)]);
                path(&[(-1., -2.), (3., 2.)]);
                path(&[(-1., 2.), (3., -2.)]);
            }
            Self::Ear => {
                path(&[
                    (-6., -1.),
                    (-5., -4.),
                    (-3., -6.),
                    (0., -7.),
                    (3., -6.),
                    (5., -4.),
                    (5.5, -1.),
                    (4., 2.),
                    (2., 4.),
                    (1., 6.),
                    (-1., 7.),
                    (-3., 6.),
                    (-4., 4.),
                ]);
                path(&[(-2.5, -1.), (-2., -3.), (0., -4.), (2., -3.), (2., -1.), (0., 1.), (0., 2.)]);
            }
            Self::Eye => {
                for d in [-1., 1.] {
                    path(&[(-7.5, 0.), (-5., 3. * d), (-2., 4.5 * d), (2., 4.5 * d), (5., 3. * d), (7.5, 0.)]);
                }
                p.circle_filled(center, 2.4, ink);
            }
        }
    }
}
