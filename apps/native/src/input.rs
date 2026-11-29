//! Keys and pointer input in dawsu!'s own terms (MAP.md W2-1): an egui key press becomes the
//! `KeyChord` the editor's keymap reads (the same commands the Tauri app's keys run), and egui's
//! modifiers become the editor's `Mods`.

use dawsu_editor::keys::{Key, KeyChord, Mods};
use eframe::egui;

/// The editor's key for an egui key; `None` for keys the editor has no name for.
pub fn key(key: egui::Key) -> Option<Key> {
    use egui::Key as E;
    Some(match key {
        E::A => Key::A, E::B => Key::B, E::C => Key::C, E::D => Key::D, E::E => Key::E, E::F => Key::F,
        E::G => Key::G, E::H => Key::H, E::I => Key::I, E::J => Key::J, E::K => Key::K, E::L => Key::L,
        E::M => Key::M, E::N => Key::N, E::O => Key::O, E::P => Key::P, E::Q => Key::Q, E::R => Key::R,
        E::S => Key::S, E::T => Key::T, E::U => Key::U, E::V => Key::V, E::W => Key::W, E::X => Key::X,
        E::Y => Key::Y, E::Z => Key::Z,
        E::Num0 => Key::D0, E::Num1 => Key::D1, E::Num2 => Key::D2, E::Num3 => Key::D3, E::Num4 => Key::D4,
        E::Num5 => Key::D5, E::Num6 => Key::D6, E::Num7 => Key::D7, E::Num8 => Key::D8, E::Num9 => Key::D9,
        E::F1 => Key::F1, E::F2 => Key::F2, E::F3 => Key::F3, E::F4 => Key::F4, E::F5 => Key::F5, E::F6 => Key::F6,
        E::F7 => Key::F7, E::F8 => Key::F8, E::F9 => Key::F9, E::F10 => Key::F10, E::F11 => Key::F11, E::F12 => Key::F12,
        E::Space => Key::Space, E::Enter => Key::Enter, E::Tab => Key::Tab, E::Escape => Key::Escape,
        E::Backspace => Key::Backspace, E::Delete => Key::Delete, E::Insert => Key::Insert,
        E::Home => Key::Home, E::End => Key::End, E::PageUp => Key::PageUp, E::PageDown => Key::PageDown,
        E::ArrowLeft => Key::Left, E::ArrowRight => Key::Right, E::ArrowUp => Key::Up, E::ArrowDown => Key::Down,
        E::Comma => Key::Comma, E::Period => Key::Period, E::Minus => Key::Minus, E::Equals => Key::Equals,
        E::Slash => Key::Slash, E::Backslash => Key::Backslash, E::Semicolon => Key::Semicolon, E::Quote => Key::Quote,
        E::OpenBracket => Key::OpenBracket, E::CloseBracket => Key::CloseBracket, E::Backtick => Key::Grave,
        _ => return None,
    })
}

pub fn mods(m: egui::Modifiers) -> Mods {
    let mut mods = Mods::NONE;
    for (on, flag) in [(m.ctrl || m.command, Mods::CTRL), (m.shift, Mods::SHIFT), (m.alt, Mods::ALT)] {
        if on {
            mods = mods.union(flag);
        }
    }
    mods
}

/// The chord an egui key press makes, for `Application::key`.
pub fn chord(pressed: egui::Key, modifiers: egui::Modifiers) -> Option<KeyChord> {
    key(pressed).map(|k| KeyChord::new(k, mods(modifiers)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_modifiers_map_to_the_editors() {
        assert_eq!(chord(egui::Key::Num3, egui::Modifiers::NONE), Some(KeyChord::new(Key::D3, Mods::NONE)));
        assert_eq!(chord(egui::Key::Z, egui::Modifiers::CTRL), Some(KeyChord::new(Key::Z, Mods::CTRL)));
        assert_eq!(chord(egui::Key::Delete, egui::Modifiers::SHIFT), Some(KeyChord::new(Key::Delete, Mods::SHIFT)));
        assert_eq!(mods(egui::Modifiers { alt: true, ctrl: true, ..Default::default() }), Mods::CTRL.union(Mods::ALT));
        assert_eq!(chord(egui::Key::Copy, egui::Modifiers::NONE), None);
    }
}
