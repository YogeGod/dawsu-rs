use super::*;
use crate::Preferences;

#[test]
fn jump_and_copy_timestamp_chords_resolve_cleanly_in_both_presets() {
    let catalogue = crate::commands::catalogue();
    for preset in ["DAW", "osu!"] {
        let prefs = Preferences { key_preset: preset.into(), ..Preferences::default() };
        let keymap = crate::shortcuts::keymap(catalogue.definitions(), &prefs);
        assert_eq!(keymap.command_for(K::new(Key::G, Mods::CTRL)), Some("jumpToTime"), "Ctrl+G in {preset} preset");
        assert_eq!(keymap.command_for(K::new(Key::C, Mods::CTRL.union(Mods::SHIFT))), Some("copyOsuTimestamp"), "Ctrl+Shift+C in {preset} preset");
        // Ctrl+C must stay mapped to Copy.
        assert_eq!(keymap.command_for(K::new(Key::C, Mods::CTRL)), Some("copy"), "Ctrl+C intact in {preset} preset");
    }
}
