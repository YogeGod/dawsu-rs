//! Hold-key tool quasimodes (Tauri `lib/quasimode.js`): a tool key tapped (under 180 ms) picks
//! that tool, held it picks the tool only until the key comes up. 4 is dual: held, it is Erase
//! until release; tapped, Tauri opens its More tools picker, which native does not have (every
//! tool has its pill), so a tap picks Erase, as the keymap's 4 did before. A pointer stroke
//! started while a key is down counts as holding it, and the old tool comes back only once the
//! stroke ends. In Keysounds mode only plain 1 to 4 reach it (Tauri `keysoundsToolKey`).

use dawsu_application::Application;
use dawsu_editor::tools::ToolKind;

pub const QUASIMODE_HOLD_MS: f64 = 180.0;
pub const MORE_TOOLS_KEY: char = '4';

/// `TOOL_COMMAND_TO_NAME`.
fn tool_of(command: &str) -> Option<ToolKind> {
    Some(match command {
        "toolSelect" => ToolKind::Select,
        "toolDraw" => ToolKind::Draw,
        "toolErase" => ToolKind::Erase,
        "toolMute" => ToolKind::Mute,
        "toolGrab" => ToolKind::Grab,
        "toolRange" => ToolKind::Range,
        "toolRamp" => ToolKind::Ramp,
        _ => return None,
    })
}

/// `singlePlainKey`: one character and no modifier, lower-cased.
fn single_plain_key(label: &str) -> Option<char> {
    let t = label.trim();
    let mut chars = t.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c != '+' => c.to_lowercase().next(),
        _ => None,
    }
}

/// `buildToolKeyMap` from the editor's shortcuts (`(command, about, keys)`): each tool's plain
/// one-key shortcuts. Only an unchanged 4 / Erase binding has dual behavior.
pub fn build_tool_key_map(shortcuts: &[(&str, &str, Vec<String>)]) -> Vec<(char, ToolKind)> {
    let mut map: Vec<(char, ToolKind)> = Vec::new();
    for (command, _, keys) in shortcuts {
        let Some(tool) = tool_of(command) else { continue };
        for key in keys.iter().filter_map(|k| single_plain_key(k)) {
            map.retain(|(k, _)| *k != key);
            map.push((key, tool));
        }
    }
    map
}

/// What the controller reads and changes (`createQuasimodeController`'s callbacks).
pub trait Host<T: Copy + Eq = ToolKind> {
    fn tool(&self) -> T;
    fn set_tool(&mut self, tool: T);
    fn dragging(&self) -> bool;
    fn open_more_tools(&mut self);
}

/// The editor as the controller's host: a tool is set only while no job runs (Tauri's `setTool`).
pub struct AppHost<'a> {
    pub app: &'a mut Application,
    /// Whether a pointer stroke on the timeline is under way.
    pub dragging: bool,
}

impl Host<ToolKind> for AppHost<'_> {
    fn tool(&self) -> ToolKind {
        self.app.tool()
    }
    fn set_tool(&mut self, tool: ToolKind) {
        if !self.app.is_busy() && self.app.tool() != tool {
            self.app.set_tool(tool);
        }
    }
    fn dragging(&self) -> bool {
        self.dragging
    }
    fn open_more_tools(&mut self) {
        self.set_tool(ToolKind::Erase);
    }
}

/// Keysounds piano-roll mode-local quasimode host (Select `1`, Scissor `2`, Draw `3`, Erase `4`).
pub struct KeysoundHost<'a> {
    pub busy: bool,
    pub tool: &'a mut crate::tools::KeysoundTool,
    pub dragging: bool,
}

impl Host<crate::tools::KeysoundTool> for KeysoundHost<'_> {
    fn tool(&self) -> crate::tools::KeysoundTool {
        *self.tool
    }
    fn set_tool(&mut self, tool: crate::tools::KeysoundTool) {
        if !self.busy && *self.tool != tool {
            *self.tool = tool;
        }
    }
    fn dragging(&self) -> bool {
        self.dragging
    }
    fn open_more_tools(&mut self) {}
}

/// The one-character name of a key, for the key map (`1`, `q`); none for the others.
pub fn key_char(key: eframe::egui::Key) -> Option<char> {
    single_plain_key(key.name())
}

#[derive(Clone, Debug)]
struct Session<T: Copy + Eq = ToolKind> {
    key: char,
    tool: T,
    dual: bool,
    prior: T,
    held: bool,
    stroke_started: bool,
    pending_restore: bool,
    started_at: f64,
}

pub struct Quasimode<T: Copy + Eq = ToolKind> {
    session: Option<Session<T>>,
}

impl<T: Copy + Eq> Default for Quasimode<T> {
    fn default() -> Self {
        Self { session: None }
    }
}

fn restore_prior<T: Copy + Eq>(host: &mut dyn Host<T>, prior: T) {
    if host.tool() != prior {
        host.set_tool(prior);
    }
}

impl<T: Copy + Eq> Quasimode<T> {
    pub fn is_active(&self) -> bool {
        self.session.is_some()
    }

    /// Tauri's hold timer: once the key has been down `QUASIMODE_HOLD_MS`, it is held, and the
    /// dual key takes Erase. Called every frame while active.
    pub fn tick(&mut self, host: &mut dyn Host<T>, now: f64) {
        if let Some(s) = self.session.as_mut()
            && !s.held
            && now - s.started_at >= QUASIMODE_HOLD_MS
        {
            s.held = true;
            if s.dual && host.tool() != s.tool {
                host.set_tool(s.tool);
            }
        }
    }

    #[expect(clippy::too_many_arguments, reason = "the key event's fields plus optional dual key")]
    pub fn key_down_with_dual(
        &mut self,
        host: &mut dyn Host<T>,
        map: &[(char, T)],
        dual_key: Option<(char, T)>,
        key: char,
        ctrl: bool,
        shift: bool,
        alt: bool,
        repeat: bool,
        now: f64,
    ) -> bool {
        if ctrl || shift || alt || host.dragging() {
            return false;
        }
        let key = key.to_lowercase().next().unwrap_or(key);
        if self.session.as_ref().is_some_and(|s| s.key == key) {
            return true;
        }
        if repeat {
            return false;
        }
        let (dual, tool) = if let Some((dk, dtool)) = dual_key
            && key == dk
        {
            (true, dtool)
        } else if let Some((_, t)) = map.iter().find(|(k, _)| *k == key) {
            (false, *t)
        } else {
            return false;
        };
        if let Some(old) = self.session.take()
            && (old.held || old.stroke_started)
        {
            restore_prior(host, old.prior);
        }
        let prior = host.tool();
        self.session = Some(Session { key, tool, dual, prior, held: false, stroke_started: false, pending_restore: false, started_at: now });
        if !dual && prior != tool {
            host.set_tool(tool);
        }
        true
    }

    /// `notifyStrokeStart`: a pointer stroke while the key is down holds it.
    pub fn stroke_start(&mut self, host: &mut dyn Host<T>) -> bool {
        let Some(s) = self.session.as_mut() else { return false };
        s.stroke_started = true;
        s.held = true;
        if s.dual && host.tool() != s.tool {
            host.set_tool(s.tool);
        }
        true
    }

    /// `notifyStrokeEnd`: the old tool comes back once a stroke the key outlived ends.
    pub fn stroke_end(&mut self, host: &mut dyn Host<T>) -> bool {
        if !self.session.as_ref().is_some_and(|s| s.pending_restore) {
            return false;
        }
        let prior = self.session.take().map(|s| s.prior);
        if let Some(prior) = prior {
            restore_prior(host, prior);
        }
        true
    }

    /// `handleKeyUp`.
    pub fn key_up(&mut self, host: &mut dyn Host<T>, key: char, now: f64) -> bool {
        let key = key.to_lowercase().next().unwrap_or(key);
        let Some(current) = self.session.as_mut().filter(|s| s.key == key) else { return false };
        if !current.held && now - current.started_at >= QUASIMODE_HOLD_MS {
            current.held = true;
        }
        if !current.held && !current.stroke_started {
            let dual = current.dual;
            self.session = None;
            if dual {
                host.open_more_tools();
            }
            return true;
        }
        if host.dragging() {
            current.pending_restore = true;
            return true;
        }
        let prior = current.prior;
        self.session = None;
        restore_prior(host, prior);
        true
    }

    /// `cancel`: a menu or window took the keyboard, or the window lost focus.
    pub fn cancel(&mut self, host: &mut dyn Host<T>, restore: bool) -> bool {
        let Some(current) = self.session.take() else { return false };
        if restore && (current.held || current.stroke_started) {
            restore_prior(host, current.prior);
        }
        true
    }
}

impl Quasimode<ToolKind> {
    /// `handleKeyDown`: whether the key was a tool key, which the keymap then does not get.
    #[expect(clippy::too_many_arguments, reason = "the key event's fields, as handleKeyDown takes them")]
    pub fn key_down(
        &mut self,
        host: &mut dyn Host<ToolKind>,
        map: &[(char, ToolKind)],
        key: char,
        ctrl: bool,
        shift: bool,
        alt: bool,
        repeat: bool,
        now: f64,
    ) -> bool {
        let dual = (MORE_TOOLS_KEY, ToolKind::Erase);
        self.key_down_with_dual(host, map, map.contains(&dual).then_some(dual), key, ctrl, shift, alt, repeat, now)
    }
}

impl crate::Native {
    pub(crate) fn handle_tool_keys(&mut self, ctx: &eframe::egui::Context, stroke_active: bool, over_graph: bool) -> Vec<eframe::egui::Key> {
        use crate::input;
        use eframe::egui;
        let now = ctx.input(|i| i.time) * 1000.0;
        let key_events: Vec<(egui::Key, bool, bool, egui::Modifiers)> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    // Key-ups always end a held key, wherever the pointer is (Tauri listens on the window).
                    egui::Event::Key { key, pressed, repeat, modifiers, .. }
                        if !*pressed || !over_graph && !crate::song_objects_ui::parts::owns_key(&self.app, *key, *modifiers) =>
                    {
                        Some((*key, *pressed, *repeat, *modifiers))
                    }
                    _ => None,
                })
                .collect()
        });
        let typing = self.musical_typing || self.app.tap_recording_armed();
        let tool_keys =
            if !stroke_active && key_events.iter().any(|(key, pressed, repeat, m)| *pressed && !*repeat && input::tap_slot(*key, *m, typing).is_none()) {
                build_tool_key_map(&self.app.shortcuts())
            } else {
                Vec::new()
            };
        let mut host = AppHost { app: &mut self.app, dragging: self.stroke || stroke_active };
        let mut taken = Vec::new();
        for (key, pressed, repeat, m) in key_events {
            let Some(c) = key_char(key) else { continue };
            if !pressed {
                self.quasimode.key_up(&mut host, c, now);
            } else if !stroke_active
                && input::tap_slot(key, m, typing).is_none()
                && self.quasimode.key_down(&mut host, &tool_keys, c, m.ctrl || m.command, m.shift, m.alt, repeat, now)
            {
                taken.push(key);
            }
        }
        self.quasimode.tick(&mut host, now);
        if self.quasimode.is_active() {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
        taken
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        tool: ToolKind,
        dragging: bool,
        picker: usize,
        calls: Vec<ToolKind>,
    }

    impl Host for Fake {
        fn tool(&self) -> ToolKind {
            self.tool
        }
        fn set_tool(&mut self, tool: ToolKind) {
            self.tool = tool;
            self.calls.push(tool);
        }
        fn dragging(&self) -> bool {
            self.dragging
        }
        fn open_more_tools(&mut self) {
            self.picker += 1;
        }
    }

    fn fake(tool: ToolKind) -> Fake {
        Fake { tool, dragging: false, picker: 0, calls: Vec::new() }
    }

    fn daw() -> Vec<(char, ToolKind)> {
        let s = |id, k: &str| (id, "", vec![k.to_string()]);
        let erase = ("toolErase", "", vec!["3".to_string(), "4".to_string()]);
        build_tool_key_map(&[s("toolSelect", "1"), s("toolDraw", "2"), erase, s("toolMute", "5"), s("toolRamp", "6")])
    }

    /// Tauri's tools-quasimode.test.mjs, case for case.
    #[test]
    fn the_key_map_follows_the_shortcuts() {
        use ToolKind::*;
        assert_eq!(daw(), [('1', Select), ('2', Draw), ('3', Erase), ('4', Erase), ('5', Mute), ('6', Ramp)]);
        let s = |id, k: &str| (id, "", vec![k.to_string()]);
        let custom = build_tool_key_map(&[s("toolSelect", "Q"), s("toolDraw", "W"), s("toolErase", "E"), s("toolRange", "R"), s("toolRamp", "Ctrl+R")]);
        assert_eq!(custom, [('q', Select), ('w', Draw), ('e', Erase), ('r', Range)]);
    }

    #[test]
    fn tapping_4_opens_more_tools_and_holding_it_erases() {
        let (mut h, mut q, map) = (fake(ToolKind::Draw), Quasimode::default(), daw());
        let mut now = 1000.0;
        assert!(q.key_down(&mut h, &map, '4', false, false, false, false, now));
        assert_eq!(h.tool, ToolKind::Draw);
        now += 60.0;
        assert!(q.key_up(&mut h, '4', now));
        assert_eq!((h.picker, h.tool), (1, ToolKind::Draw));

        assert!(q.key_down(&mut h, &map, '4', false, false, false, false, now));
        now += QUASIMODE_HOLD_MS;
        q.tick(&mut h, now);
        assert_eq!(h.tool, ToolKind::Erase);
        assert!(q.key_up(&mut h, '4', now));
        assert_eq!((h.picker, h.tool), (1, ToolKind::Draw));
        assert_eq!(h.calls, [ToolKind::Erase, ToolKind::Draw]);
    }

    #[test]
    fn a_stroke_with_4_down_erases_until_the_stroke_ends() {
        let (mut h, mut q, map) = (fake(ToolKind::Select), Quasimode::default(), daw());
        assert!(q.key_down(&mut h, &map, '4', false, false, false, false, 0.0));
        h.dragging = true;
        assert!(q.stroke_start(&mut h));
        assert_eq!(h.tool, ToolKind::Erase);
        assert!(q.key_up(&mut h, '4', 30.0));
        assert_eq!((h.tool, h.picker), (ToolKind::Erase, 0));
        h.dragging = false;
        assert!(q.stroke_end(&mut h));
        assert_eq!(h.tool, ToolKind::Select);
    }

    #[test]
    fn a_tap_keeps_the_tool_and_a_hold_gives_it_back() {
        let (mut h, mut q, map) = (fake(ToolKind::Select), Quasimode::default(), daw());
        let mut now = 0.0;
        assert!(q.key_down(&mut h, &map, '2', false, false, false, false, now));
        assert_eq!(h.tool, ToolKind::Draw);
        now += 50.0;
        assert!(q.key_up(&mut h, '2', now));
        assert_eq!(h.tool, ToolKind::Draw);

        assert!(q.key_down(&mut h, &map, '1', false, false, false, false, now));
        assert_eq!(h.tool, ToolKind::Select);
        now += 200.0;
        assert!(q.key_up(&mut h, '1', now));
        assert_eq!(h.tool, ToolKind::Draw);

        let mut guarded = Quasimode::default();
        h.dragging = true;
        assert!(!guarded.key_down(&mut h, &map, '1', false, false, false, false, now));
        assert_eq!(h.tool, ToolKind::Draw);
        h.dragging = false;
        assert!(guarded.key_down(&mut h, &map, '3', false, false, false, false, now));
        assert_eq!(h.tool, ToolKind::Erase);
        guarded.stroke_start(&mut h);
        assert!(guarded.cancel(&mut h, true));
        assert_eq!(h.tool, ToolKind::Draw);
    }
}
