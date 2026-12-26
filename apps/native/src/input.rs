//! Turns egui key presses into the `KeyChord` and `Mods` the editor's keymap reads.

use dawsu_application::Application;
use dawsu_editor::keys::{Key, KeyChord, Mods};
use eframe::egui;

/// The digits as egui reports them, the key that stands for each one on the number pad, and its
/// name in the keymap. egui has no keys for the number pad, and Windows has no F26 to F35.
const NUMBER_PAD: [(egui::Key, egui::Key, Key); 10] = [
    (egui::Key::Num0, egui::Key::F26, Key::NumPad0),
    (egui::Key::Num1, egui::Key::F27, Key::NumPad1),
    (egui::Key::Num2, egui::Key::F28, Key::NumPad2),
    (egui::Key::Num3, egui::Key::F29, Key::NumPad3),
    (egui::Key::Num4, egui::Key::F30, Key::NumPad4),
    (egui::Key::Num5, egui::Key::F31, Key::NumPad5),
    (egui::Key::Num6, egui::Key::F32, Key::NumPad6),
    (egui::Key::Num7, egui::Key::F33, Key::NumPad7),
    (egui::Key::Num8, egui::Key::F34, Key::NumPad8),
    (egui::Key::Num9, egui::Key::F35, Key::NumPad9),
];

/// The editor's key for an egui key; `None` for keys the editor has no name for.
pub fn key(key: egui::Key) -> Option<Key> {
    use egui::Key as E;
    Some(match key {
        E::A => Key::A,
        E::B => Key::B,
        E::C => Key::C,
        E::D => Key::D,
        E::E => Key::E,
        E::F => Key::F,
        E::G => Key::G,
        E::H => Key::H,
        E::I => Key::I,
        E::J => Key::J,
        E::K => Key::K,
        E::L => Key::L,
        E::M => Key::M,
        E::N => Key::N,
        E::O => Key::O,
        E::P => Key::P,
        E::Q => Key::Q,
        E::R => Key::R,
        E::S => Key::S,
        E::T => Key::T,
        E::U => Key::U,
        E::V => Key::V,
        E::W => Key::W,
        E::X => Key::X,
        E::Y => Key::Y,
        E::Z => Key::Z,
        E::Num0 => Key::D0,
        E::Num1 => Key::D1,
        E::Num2 => Key::D2,
        E::Num3 => Key::D3,
        E::Num4 => Key::D4,
        E::Num5 => Key::D5,
        E::Num6 => Key::D6,
        E::Num7 => Key::D7,
        E::Num8 => Key::D8,
        E::Num9 => Key::D9,
        E::F1 => Key::F1,
        E::F2 => Key::F2,
        E::F3 => Key::F3,
        E::F4 => Key::F4,
        E::F5 => Key::F5,
        E::F6 => Key::F6,
        E::F7 => Key::F7,
        E::F8 => Key::F8,
        E::F9 => Key::F9,
        E::F10 => Key::F10,
        E::F11 => Key::F11,
        E::F12 => Key::F12,
        E::Space => Key::Space,
        E::Enter => Key::Enter,
        E::Tab => Key::Tab,
        E::Escape => Key::Escape,
        E::Backspace => Key::Backspace,
        E::Delete => Key::Delete,
        E::Insert => Key::Insert,
        E::Home => Key::Home,
        E::End => Key::End,
        E::PageUp => Key::PageUp,
        E::PageDown => Key::PageDown,
        E::ArrowLeft => Key::Left,
        E::ArrowRight => Key::Right,
        E::ArrowUp => Key::Up,
        E::ArrowDown => Key::Down,
        E::Comma => Key::Comma,
        E::Period => Key::Period,
        E::Minus => Key::Minus,
        E::Equals => Key::Equals,
        E::Slash => Key::Slash,
        E::Backslash => Key::Backslash,
        E::Semicolon => Key::Semicolon,
        E::Quote => Key::Quote,
        E::OpenBracket => Key::OpenBracket,
        E::CloseBracket => Key::CloseBracket,
        E::Backtick => Key::Grave,
        // Only Windows has the stand-ins; elsewhere these are real keys.
        other if cfg!(any(windows, test)) => NUMBER_PAD.iter().find(|(_, pad, _)| *pad == other)?.2,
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

/// While `armed`, A to L and Semicolon tap lanes 1 to 10 (no modifiers). The Numpad cannot tap: its
/// keys run their own commands, and one without a command counts as the digit, where 1 to 4 pick the tools.
pub fn tap_slot(key: egui::Key, modifiers: egui::Modifiers, armed: bool) -> Option<usize> {
    use egui::Key as K;
    if !armed || modifiers.ctrl || modifiers.shift || modifiers.alt || modifiers.command {
        return None;
    }
    [K::A, K::S, K::D, K::F, K::G, K::H, K::J, K::K, K::L, K::Semicolon].iter().position(|k| *k == key)
}

/// Whether a chord is one of the home-row taps, which Tap record takes instead of the keymap.
pub fn tap_slot_chord(chord: &KeyChord) -> bool {
    chord.mods == Mods::NONE && [Key::A, Key::S, Key::D, Key::F, Key::G, Key::H, Key::J, Key::K, Key::L, Key::Semicolon].contains(&chord.key)
}

/// The chord an egui key press makes, for `Application::key`.
pub fn chord(pressed: egui::Key, modifiers: egui::Modifiers) -> Option<KeyChord> {
    key(pressed).map(|k| KeyChord::new(k, mods(modifiers)))
}

#[cfg(test)]
thread_local! {
    /// The virtual keys that count as down in a window test.
    pub(crate) static KEYS_DOWN_FOR_TEST: std::cell::RefCell<Vec<i32>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Whether the key with this Windows virtual key code is down.
#[cfg(test)]
fn key_is_down(code: i32) -> bool {
    KEYS_DOWN_FOR_TEST.with_borrow(|down| down.contains(&code))
}

#[cfg(all(windows, not(test)))]
fn key_is_down(code: i32) -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetKeyState(vkey: i32) -> i16;
    }
    // SAFETY: GetKeyState takes any number, holds no pointer and only reads this thread's key state.
    unsafe { GetKeyState(code) < 0 }
}

/// Only Windows is asked.
#[cfg(all(not(windows), not(test)))]
fn key_is_down(_code: i32) -> bool {
    false
}

/// The number pad's stand-in for a pressed digit, when `down` says that its key there is down and
/// the digit above the letters is not.
fn number_pad_key(pressed: egui::Key, down: impl Fn(i32) -> bool) -> Option<egui::Key> {
    let digit = NUMBER_PAD.iter().position(|(digit, ..)| *digit == pressed)?;
    (down(0x60 + digit as i32) && !down(0x30 + digit as i32)).then_some(NUMBER_PAD[digit].1)
}

fn number_pad_chord(pressed: egui::Key, modifiers: egui::Modifiers, down: impl Fn(i32) -> bool) -> Option<KeyChord> {
    chord(number_pad_key(pressed, down).unwrap_or(pressed), modifiers)
}

/// The chord of a key pressed right now. A digit of the number pad is a key of its own.
pub fn pressed_chord(pressed: egui::Key, modifiers: egui::Modifiers) -> Option<KeyChord> {
    number_pad_chord(pressed, modifiers, key_is_down)
}

/// Gives this frame's presses of number pad digits that have a command their own key, so nothing
/// reads them as digits. Keysounds has only some of the commands. A key held down stops only once: a
/// second Stop would go to the start.
pub fn name_number_pad(ctx: &egui::Context, app: &Application, keysounds: bool) {
    let command = |key, modifiers| {
        if keysounds {
            return crate::keysound_keys::shared_command(app, key, modifiers);
        }
        app.keymap().commands_for(chord(key, modifiers)?.combination()).next()
    };
    ctx.input_mut(|i| {
        i.events.retain_mut(|event| {
            if let egui::Event::Key { key, pressed: true, repeat, modifiers, .. } = event
                && let Some(pad) = number_pad_key(*key, key_is_down)
                && let Some(id) = command(pad, *modifiers)
            {
                *key = pad;
                return !(*repeat && id == "stop");
            }
            true
        });
    });
}

/// Converts egui's synthetic clipboard events (`Cut`, `Copy`, `Paste`) emitted by winit/eframe
/// into their standard editor `KeyChord` equivalents. Ctrl+V with only a picture on the system
/// clipboard (a screenshot) comes as `PasteImage`: the hits paste from dawsu!'s own clipboard all
/// the same.
pub fn clipboard_chord(event: &egui::Event) -> Option<KeyChord> {
    match event {
        egui::Event::Cut => Some(KeyChord::new(Key::X, Mods::CTRL)),
        egui::Event::Copy => Some(KeyChord::new(Key::C, Mods::CTRL)),
        egui::Event::Paste(_) | egui::Event::PasteImage(_) => Some(KeyChord::new(Key::V, Mods::CTRL)),
        _ => None,
    }
}

/// The text line Copy and Cut of notes put on the system clipboard. A real window only sends
/// Ctrl+V when the clipboard holds something (as `Paste` or `PasteImage`), so this keeps the next
/// Ctrl+V reaching dawsu! after a copy; the notes themselves paste from dawsu!'s own clipboard.
pub const CLIPBOARD_TEXT: &str = "dawsu! notes";

/// Runs `app.command(id)` and, when it copies or cuts selected hits, puts [`CLIPBOARD_TEXT`] on
/// the system clipboard so a later Ctrl+V reaches dawsu! just as after Ctrl+C / Ctrl+X.
pub fn run_command_with_clipboard(ctx: &egui::Context, app: &mut dawsu_application::Application, id: &str) {
    let copies = matches!(id, "copy" | "cut") && !app.is_busy() && !app.is_stroke_open() && app.document().is_some_and(|d| !d.composer.selected.is_empty());
    app.command(id);
    if copies {
        ctx.copy_text(CLIPBOARD_TEXT.to_owned());
    }
}

/// True when this frame's events hold a Copy or Cut: egui's `Copy`/`Cut` events (a real window)
/// or Ctrl+C / Ctrl+X key presses (Keysounds' own key handling).
pub fn copy_or_cut_pressed(events: &[egui::Event]) -> bool {
    events.iter().any(|e| match e {
        egui::Event::Copy | egui::Event::Cut => true,
        egui::Event::Key { key: egui::Key::C | egui::Key::X, pressed: true, modifiers, .. } => {
            (modifiers.ctrl || modifiers.command) && !modifiers.shift && !modifiers.alt
        }
        _ => false,
    })
}

/// Collects editor `KeyChord` presses for Hitsounds/Drums from the frame's `egui::Event` stream,
/// handling both `Event::Key` and synthetic `Event::Cut`/`Copy`/`Paste` without double-firing
/// when a platform emits both in the same frame.
pub fn collect_editor_chords(
    events: &[egui::Event],
    over_graph: bool,
    browser_keys: bool,
    mark_keys: bool,
    over_mixer: bool,
    taken: &[egui::Key],
) -> Vec<KeyChord> {
    let mut out = Vec::new();
    let mut seen_clipboard = [false; 3]; // Cut, Copy, Paste
    let clip_slot = |c: KeyChord| -> Option<usize> {
        if c.mods != Mods::CTRL {
            return None;
        }
        match c.key {
            Key::X => Some(0),
            Key::C => Some(1),
            Key::V => Some(2),
            _ => None,
        }
    };
    for e in events {
        let maybe = match e {
            egui::Event::Key { key, pressed: true, .. } if over_graph && *key != egui::Key::Space => None,
            // A focused Browser sample row takes plain Up, Down, Enter, Space and F (favorite).
            egui::Event::Key {
                key: egui::Key::ArrowUp | egui::Key::ArrowDown | egui::Key::Enter | egui::Key::Space | egui::Key::F,
                pressed: true,
                modifiers,
                ..
            } if browser_keys && !(modifiers.ctrl || modifiers.alt || modifiers.shift || modifiers.command) => None,
            egui::Event::Key { key: egui::Key::ArrowLeft | egui::Key::ArrowRight | egui::Key::Home | egui::Key::End, pressed: true, .. } if mark_keys => None,
            egui::Event::Key { key, pressed: true, modifiers, .. }
                if taken.contains(key) && !(modifiers.ctrl || modifiers.shift || modifiers.alt || modifiers.command) =>
            {
                None
            }
            egui::Event::Key { key, pressed: true, modifiers, .. }
                if over_mixer
                    && !(modifiers.ctrl || modifiers.alt || modifiers.command)
                    && matches!(
                        key,
                        egui::Key::ArrowUp
                            | egui::Key::ArrowDown
                            | egui::Key::ArrowLeft
                            | egui::Key::ArrowRight
                            | egui::Key::PageUp
                            | egui::Key::PageDown
                            | egui::Key::Home
                            | egui::Key::End
                    ) =>
            {
                None
            }
            egui::Event::Key { key, pressed: true, modifiers, .. } => chord(*key, *modifiers),
            egui::Event::Cut | egui::Event::Copy | egui::Event::Paste(_) | egui::Event::PasteImage(_) if !over_graph => clipboard_chord(e),
            _ => None,
        };
        if let Some(c) = maybe {
            if let Some(slot) = clip_slot(c) {
                if seen_clipboard[slot] {
                    continue;
                }
                seen_clipboard[slot] = true;
            }
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tauri's tap-record test: the home row only while armed, no modifiers.
    #[test]
    fn the_home_row_taps_lanes_only_while_armed() {
        assert_eq!(tap_slot(egui::Key::A, egui::Modifiers::NONE, true), Some(0));
        assert_eq!(tap_slot(egui::Key::L, egui::Modifiers::NONE, true), Some(8));
        assert_eq!(tap_slot(egui::Key::A, egui::Modifiers::NONE, false), None);
        assert_eq!(tap_slot(egui::Key::A, egui::Modifiers::SHIFT, true), None);
        assert_eq!(tap_slot(egui::Key::Q, egui::Modifiers::NONE, true), None);
    }

    #[test]
    fn keys_and_modifiers_map_to_the_editors() {
        assert_eq!(chord(egui::Key::Num3, egui::Modifiers::NONE), Some(KeyChord::new(Key::D3, Mods::NONE)));
        assert_eq!(chord(egui::Key::Z, egui::Modifiers::CTRL), Some(KeyChord::new(Key::Z, Mods::CTRL)));
        assert_eq!(chord(egui::Key::Delete, egui::Modifiers::SHIFT), Some(KeyChord::new(Key::Delete, Mods::SHIFT)));
        assert_eq!(mods(egui::Modifiers { alt: true, ctrl: true, ..Default::default() }), Mods::CTRL.union(Mods::ALT));
        assert_eq!(chord(egui::Key::Copy, egui::Modifiers::NONE), None);
    }

    #[test]
    fn a_digit_of_the_number_pad_is_a_key_of_its_own() {
        let with_down = |down: &[i32]| number_pad_chord(egui::Key::Num1, egui::Modifiers::NONE, |code| down.contains(&code)).unwrap().key;
        assert_eq!(with_down(&[0x61]), Key::NumPad1);
        assert_eq!(with_down(&[0x31]), Key::D1);
        assert_eq!(with_down(&[0x31, 0x61]), Key::D1, "both down");
    }

    #[test]
    fn copy_or_cut_needs_the_event_or_plain_ctrl_c_or_x() {
        let key = |key, modifiers| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        assert!(copy_or_cut_pressed(&[egui::Event::Copy]));
        assert!(copy_or_cut_pressed(&[egui::Event::Cut]));
        assert!(copy_or_cut_pressed(&[key(egui::Key::X, egui::Modifiers::CTRL)]));
        assert!(!copy_or_cut_pressed(&[key(egui::Key::C, egui::Modifiers::NONE)]));
        assert!(!copy_or_cut_pressed(&[key(egui::Key::C, egui::Modifiers::CTRL | egui::Modifiers::SHIFT)]));
        assert!(!copy_or_cut_pressed(&[egui::Event::Paste("x".into())]));
    }

    /// R-DRUMS-COPY-PASTE: with only a picture on the system clipboard (a screenshot), a real
    /// window turns Ctrl+V into `PasteImage`, never `Paste` or a key press: it still pastes the hits.
    #[test]
    fn ctrl_v_with_a_picture_on_the_clipboard_still_pastes_hits() {
        let image = egui::Event::PasteImage(std::sync::Arc::new(egui::ColorImage::filled([1, 1], egui::Color32::BLACK)));
        let paste = KeyChord::new(Key::V, Mods::CTRL);
        assert_eq!(clipboard_chord(&image), Some(paste));
        assert_eq!(collect_editor_chords(std::slice::from_ref(&image), false, false, false, false, &[]), vec![paste]);
        assert_eq!(collect_editor_chords(&[image.clone(), egui::Event::Paste("x".into())], false, false, false, false, &[]), vec![paste], "one paste");
        assert!(collect_editor_chords(&[image], true, false, false, false, &[]).is_empty(), "a window over the lanes keeps it");
    }
}
