//! Step catalogs for dawsu!'s two separate tours:
//! 1. **Guided Tour (`TourKind::Guided`, 24 steps):** un-skippable on first run (closable when
//!    re-opened from Help), covering core Hitsounds, Drums, and Keysounds controls.
//! 2. **Extended Deep-Dive Tour (`TourKind::Extended`, 32 steps):** always skippable, organized into
//!    8 chapters covering every screen, panel, and workflow in depth.
//!
//! Single source of truth for both the in-app spotlight overlay and the matching GitHub tutorials
//! (`docs/wiki/Guided-Tour.md` and `docs/wiki/Extended-Tour.md`).

use crate::tour_targets::TourTarget;

#[cfg(test)]
pub const GUIDED_STEP_COUNT: usize = 24;
#[cfg(test)]
pub const EXTENDED_STEP_COUNT: usize = 32;

/// Which tour is active.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TourKind {
    #[default]
    Guided,
    Extended,
}

#[cfg(test)]
impl TourKind {
    pub fn step_count(self) -> usize {
        match self {
            Self::Guided => GUIDED_STEP_COUNT,
            Self::Extended => EXTENDED_STEP_COUNT,
        }
    }
}

/// Preferred side for the floating tour card relative to the spotlight cutout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardSide {
    Below,
    Above,
    Right,
    Left,
}

/// Which workspace mode / screen should be active while a tour step is displayed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TourMode {
    Hitsounds,
    Drums,
    Keysounds,
    Overview,
}

/// Declarative UI staging for a tour step so every spotlight highlights a real visible control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TourStage {
    pub mode: TourMode,
    pub inspector: bool,
    pub controller: bool,
    pub mixer: bool,
    pub browser_tab: Option<&'static str>,
    pub slider_lanes: bool,
}

impl TourStage {
    const fn editor(inspector: bool, controller: bool) -> Self {
        Self { mode: TourMode::Hitsounds, inspector, controller, mixer: false, browser_tab: None, slider_lanes: false }
    }
    const fn drums() -> Self {
        Self { mode: TourMode::Drums, inspector: true, controller: true, mixer: false, browser_tab: None, slider_lanes: false }
    }
    const fn keysounds() -> Self {
        Self { mode: TourMode::Keysounds, inspector: true, controller: false, mixer: false, browser_tab: None, slider_lanes: false }
    }
    const fn overview() -> Self {
        Self { mode: TourMode::Overview, inspector: false, controller: false, mixer: false, browser_tab: None, slider_lanes: false }
    }
}

/// One spotlight card definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TourStep {
    pub chapter: &'static str,
    pub target: TourTarget,
    pub side: CardSide,
    pub title: &'static str,
    pub body: String,
    pub slug: &'static str,
    pub stage: TourStage,
}

/// Returns steps for `kind` with the active Draw shortcut interpolated.
pub fn steps_for(kind: TourKind, draw_key: Option<&str>) -> Vec<TourStep> {
    match kind {
        TourKind::Guided => guided_steps(draw_key),
        TourKind::Extended => extended_steps(draw_key),
    }
}

/// 24-step first-run Guided Tour (Hitsounds + Drums + Keysounds).
pub fn guided_steps(draw_key: Option<&str>) -> Vec<TourStep> {
    let draw = draw_key.map_or_else(|| "Draw".to_string(), |k| format!("Draw ({k})"));
    vec![
        TourStep {
            chapter: "Top Bar",
            target: TourTarget::BrandMenus,
            side: CardSide::Below,
            title: "Home, Menus & Command Search",
            body: "Click the dawsu! logo anytime to return to the Start screen without losing unsaved edits. Open the Menus button for File, Edit, View, Map, Audio, and Help actions, or press Ctrl+K (Search) to run any command instantly.".into(),
            slug: "home-menus-search",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "Top Bar",
            target: TourTarget::Transport,
            side: CardSide::Below,
            title: "Transport, Loop & Timecode",
            body: "Jump to the start or end, toggle Cycle looping over a ruler range, play or stop (Space), and arm Tap/MIDI recording. Live Bar.beat, BPM, and Time Signature sit beside the selection timestamp (click it to copy a modding link).".into(),
            slug: "transport-timecode",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "Top Bar",
            target: TourTarget::WorkspaceSwitch,
            side: CardSide::Below,
            title: "Focus & Studio Workspace Modes",
            body: "Switch between Focus (a streamlined toolbar with core hitsounding tools) and Studio (the full toolbar with Event Color, Object lines, Playhead controls, and Drum VST3). Your choice saves automatically.".into(),
            slug: "focus-studio-switch",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "Top Bar",
            target: TourTarget::HeaderActions,
            side: CardSide::Below,
            title: "Overview, Export & Save",
            body: "Press F2 or click Overview to inspect every difficulty in your mapset at once. Save (Ctrl+S) writes only the open difficulty with automatic backups; Export… copies your hitsounds cleanly across the rest of the spread.".into(),
            slug: "overview-export-save",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "Toolbar",
            target: TourTarget::RibbonModes,
            side: CardSide::Below,
            title: "Hitsounds, Drums & Keysounds Modes",
            body: "Work across three synchronized views: Hitsounds for classic osu! sample lanes, Drums for kit-based drumming and VST3 instruments, and Keysounds for the piano roll editor. All three share the same song timeline.".into(),
            slug: "editor-modes",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "Toolbar",
            target: TourTarget::RibbonColor,
            side: CardSide::Below,
            title: "Color Pill & Volume / Lane Colors",
            body: "Click the Color swatch to switch all timeline hit diamonds between Volume-coded colors and actual Lane colors. When hits are selected, pick any of the 16 swatches to give those hits an independent color override.".into(),
            slug: "color-pill-toggle",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "Toolbar",
            target: TourTarget::RibbonTools,
            side: CardSide::Below,
            title: "Editing Tools (Select, Draw, Erase & More)",
            body: format!("Use Select to box-select and drag hits, {draw} to place hits on the grid, and Erase to delete them. Open the dropdown arrow for Grab (pan), Range, Mute, and Ramp (smooth volume fades)."),
            slug: "editing-tools",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "Toolbar",
            target: TourTarget::RibbonVolume,
            side: CardSide::Below,
            title: "Insert Volume & Quick Presets",
            body: "Sets the volume of every new hit you draw. Click the dropdown to pick quick volume presets or match the volume of the current section so new hits blend in naturally.".into(),
            slug: "insert-volume",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "Toolbar",
            target: TourTarget::RibbonAuditionPlayhead,
            side: CardSide::Below,
            title: "Audition, Object Lines & Playhead",
            body: "Audition plays a sample whenever you place or select a hit; Object lines draws vertical guides under every gameplay circle and slider. Next to it, toggle Follow, Center playhead, and Return on stop.".into(),
            slug: "audition-playhead",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "Toolbar",
            target: TourTarget::RibbonSnap,
            side: CardSide::Below,
            title: "Beat Snap & Grid / Objects Mode",
            body: "Drag the Snap slider to pick beat subdivisions (1/1 to 1/16, triplets, or custom divisors) or click the label to toggle snapping. Switch Grid to Objects to snap hits directly onto osu! gameplay objects.".into(),
            slug: "beat-snap",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "Toolbar",
            target: TourTarget::RibbonPanels,
            side: CardSide::Below,
            title: "Compact Toolbar & Panel Toggles",
            body: "Toggle Compact toolbar for an icon-only bar on tighter screens. The three switches beside it show or hide the Left Inspector, the bottom Volume & Mixer drawer, and the right Side Panel.".into(),
            slug: "toolbar-panels",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "Timeline",
            target: TourTarget::BaseDiffStrip,
            side: CardSide::Below,
            title: "Base & Difficulty Strip",
            body: "Click any difficulty tab to switch diffs instantly. Turn on Shared Base to capture one master hitsound layer, preview matched vs. missing hits across diffs, and apply changes to the whole spread via Base Studio….".into(),
            slug: "base-diff-strip",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "Timeline",
            target: TourTarget::LanesHeader,
            side: CardSide::Right,
            title: "Lanes Controls & Track Coloring",
            body: "Filter between all lanes and Used only with Lane options, or click + Add lane to create a custom sample lane. Hover any lane or folder header and Ctrl+Alt+Scroll (or Alt-click) to cycle its color.".into(),
            slug: "lanes-controls",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "Timeline",
            target: TourTarget::SongObjectsWave,
            side: CardSide::Below,
            title: "Song · Objects & Drum Transients",
            body: "Gameplay circles and sliders sit directly over the song waveform, with bright Kick, Snare, and Hat transient lines to guide timing. Click a slider head or tail to highlight it, toggle Song/Drums stems, or press W/E/R on selected objects.".into(),
            slug: "song-objects-waveform",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "Timeline",
            target: TourTarget::SliderSounds,
            side: CardSide::Below,
            title: "Slider Sounds & Clickable Ticks",
            body: "Expand Slider sounds to edit slider slides, slide whistles, and ticks right on the beat grid. Click any osu!-style slider track to toggle or edit it, and click any circular tick dot to swap or browse a custom tick sample.".into(),
            slug: "slider-sounds",
            stage: TourStage { mode: TourMode::Hitsounds, inspector: false, controller: false, mixer: false, browser_tab: None, slider_lanes: true },
        },
        TourStep {
            chapter: "Timeline",
            target: TourTarget::FolderAndTimeline,
            side: CardSide::Above,
            title: "Sample-Set Folders & Timeline Grid",
            body: "Normal, Soft, and Drum folders group your lanes and display their sample-set badge right across the timeline. Color folders or individual lanes, mute (M) or solo (S) tracks, and drag hits freely across beats.".into(),
            slug: "folders-timeline",
            stage: TourStage::editor(false, false),
        },
        TourStep {
            chapter: "Panels",
            target: TourTarget::LeftInspector,
            side: CardSide::Right,
            title: "Left Inspector & Live Map Preview",
            body: "Inspect the active lane and selected hits: tweak sample set, additions, volume, and custom index, edit Sample & Routing (including the built-in Sample Editor), or watch a live osu! Map Preview as you play.".into(),
            slug: "left-inspector",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "Panels",
            target: TourTarget::BottomDrawer,
            side: CardSide::Above,
            title: "Volume Controller & Live Mixer",
            body: "Drag per-note volume bars or switch to Line mode to paint smooth green-line volume curves across sections. Switch to Mixer for per-lane faders, peak meters, mute/solo, and audio FX chains.".into(),
            slug: "volume-mixer",
            stage: TourStage::editor(false, true),
        },
        TourStep {
            chapter: "Panels",
            target: TourTarget::RightBrowser,
            side: CardSide::Left,
            title: "Sample Browser & Side Panel",
            body: "Browse your installed Hitsound and Drum Sample Packs, audition clips on click, and drag samples straight onto lanes. Pop out the full wide Sample Browser while keeping the docked Media tab open, or switch to History, Bookmarks, and Difficulty tabs.".into(),
            slug: "sample-browser",
            stage: TourStage { mode: TourMode::Hitsounds, inspector: false, controller: true, mixer: false, browser_tab: Some("media"), slider_lanes: false },
        },
        TourStep {
            chapter: "Panels",
            target: TourTarget::OverviewAndStatus,
            side: CardSide::Above,
            title: "Objects Overview, Speed & Status Bar",
            body: "Click or drag the mini-map to jump anywhere in the song, and step through or fix issues directly on the left. Below it, switch playback speed inline (25%–150%), toggle Keep Pitch, and check audio output and hit counts.".into(),
            slug: "overview-status-bar",
            stage: TourStage::editor(false, true),
        },
        // Drums mode (2 focused steps)
        TourStep {
            chapter: "Drums Mode",
            target: TourTarget::RibbonDrumInstrument,
            side: CardSide::Below,
            title: "Drums Mode, Kit Menu & Drum VST3",
            body: "Switch to Drums to map hitsounds like a real drum kit. Click the Drum instrument slot to load a Windows VST3 drum plugin, or open the Kit menu (or click Drums again) for Drum Map Setup, community pack maps, and kit pack bouncing.".into(),
            slug: "drums-kit-vst3",
            stage: TourStage::drums(),
        },
        TourStep {
            chapter: "Drums Mode",
            target: TourTarget::FolderAndTimeline,
            side: CardSide::Above,
            title: "Drums Lanes, Instrument Colors & Routing",
            body: "Drum rows group kicks, snares, hats, toms, and cymbals cleanly regardless of raw osu! filenames. Use Ctrl+Alt+Scroll on any row to tint its instrument color, audition live hits, and save straight back to standard osu! hitsounds.".into(),
            slug: "drums-lanes-routing",
            stage: TourStage::drums(),
        },
        // Keysounds mode (2 focused steps)
        TourStep {
            chapter: "Keysounds Mode",
            target: TourTarget::RibbonKeysoundInstrument,
            side: CardSide::Below,
            title: "Keysounds Instrument, Tools & Ghosts",
            body: "Switch to Keysounds for melodic piano-roll editing synced to your map. Pick a built-in synth, SoundFont, or VST3 instrument here; use Select (1), Scissor split (2), Pencil draw (3), and Erase (4), plus Ghosts and Musical Typing (Alt+K).".into(),
            slug: "keysounds-toolbar",
            stage: TourStage::keysounds(),
        },
        TourStep {
            chapter: "Keysounds Mode",
            target: TourTarget::KeysoundRoll,
            side: CardSide::Above,
            title: "Piano Roll, Live Recording & Export",
            body: "Draw notes aligned to beats or gameplay objects, hold keys in Musical Typing or play a MIDI keyboard while recording, shape note velocities below, and bounce finished phrases straight into osu! hitsounds via Export to Hitsounds.".into(),
            slug: "keysounds-piano-roll",
            stage: TourStage::keysounds(),
        },
    ]
}

/// 32-step skippable Extended Deep-Dive Tour covering every screen, panel, and workflow.
pub fn extended_steps(draw_key: Option<&str>) -> Vec<TourStep> {
    let draw = draw_key.map_or_else(|| "Draw".to_string(), |k| format!("Draw ({k})"));
    vec![
        // Chapter 1: Mapset Overview & Navigation
        TourStep {
            chapter: "1 · Mapset Overview",
            target: TourTarget::OverviewCanvas,
            side: CardSide::Above,
            title: "Mapset Overview Screen (F2)",
            body: "Press F2 anytime to see every difficulty in your mapset stacked as star-rating-colored tracks with kiai section bands and volume tiers. Click a track to audition it live, or double-click any difficulty to jump straight into editing.".into(),
            slug: "ext-01-mapset-overview",
            stage: TourStage::overview(),
        },
        TourStep {
            chapter: "1 · Mapset Overview",
            target: TourTarget::HeaderActions,
            side: CardSide::Below,
            title: "Safe Saving, Automatic Backups & Export",
            body: "Opening a map never modifies disk files. Save (Ctrl+S) writes only the active .osu file after backing up the previous version out of your Songs folder, and Export… previews exact .osu diffs before copying hitsounds to other difficulties.".into(),
            slug: "ext-02-safe-save-export",
            stage: TourStage::editor(true, true),
        },
        // Chapter 2: Top Bar & Transport
        TourStep {
            chapter: "2 · Top Bar & Transport",
            target: TourTarget::BrandMenus,
            side: CardSide::Below,
            title: "Home Logo, Menus & Ctrl+K Command Palette",
            body: "Click dawsu! to visit the Start screen (practice sandbox, Songs folder, OS drag-and-drop) while keeping your map loaded. Menus organize every action; Ctrl+K searches any command, tool, or view setting from the keyboard.".into(),
            slug: "ext-03-brand-menus-search",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "2 · Top Bar & Transport",
            target: TourTarget::Transport,
            side: CardSide::Below,
            title: "Transport, Cycle Region & Modding Timestamps",
            body: "Control playback with Space, jump to first/last hit (Z/V), drag the upper ruler to loop or skip a Cycle range, or arm Tap/MIDI recording. Click the Selection timestamp readout to copy a ready-to-paste osu! modding timestamp with combo numbers.".into(),
            slug: "ext-04-transport-cycle",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "2 · Top Bar & Transport",
            target: TourTarget::WorkspaceSwitch,
            side: CardSide::Below,
            title: "Focus vs. Studio Toolbar Presets",
            body: "Focus keeps the toolbar minimal for rapid hitsounding on smaller screens; Studio unlocks Event Color, Object lines, Playhead controls, and the Drum VST3 slot right on the ribbon. Flip anytime without losing layout state.".into(),
            slug: "ext-05-focus-studio",
            stage: TourStage::editor(true, true),
        },
        // Chapter 3: Hitsounds Ribbon & Core Tools
        TourStep {
            chapter: "3 · Hitsounds Ribbon",
            target: TourTarget::RibbonModes,
            side: CardSide::Below,
            title: "Mode Switcher & Default Hitsounding",
            body: "Switch seamlessly between Hitsounds, Drums, and Keysounds on the left. Beside the modes, toggle Default hitsounding to restrict edits strictly to osu!'s 12 built-in skin sounds with smart-swapping and zero extra sample files.".into(),
            slug: "ext-06-modes-default",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "3 · Hitsounds Ribbon",
            target: TourTarget::RibbonColor,
            side: CardSide::Below,
            title: "Color Pill: Volume vs. Lane Mode & Event Overrides",
            body: "Open the Color pill anytime — even with nothing selected — to switch timeline hit diamonds between Volume-coded colors and actual Lane colors. With hits selected, pick any of the 16 swatches to override their color without dirtying the .osu file.".into(),
            slug: "ext-07-color-pill",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "3 · Hitsounds Ribbon",
            target: TourTarget::RibbonTools,
            side: CardSide::Below,
            title: "Full Toolset: Select, Grab, Range, Draw, Erase, Mute & Ramp",
            body: format!("Use Select to move and box-select hits, {draw} to place hits, and Erase to remove them. Open the arrow menu for Grab (pan), Range (copy/paste sections), Mute (silence hits), and Ramp (linear, ease, or S-curve volume fades)."),
            slug: "ext-08-tools-full",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "3 · Hitsounds Ribbon",
            target: TourTarget::RibbonVolume,
            side: CardSide::Below,
            title: "Insert Volume & Section-Matched Presets",
            body: "Controls the velocity of newly placed hits. Open the preset menu for fast level jumps or enable section matching so newly drawn hits automatically match surrounding green-line volume.".into(),
            slug: "ext-09-insert-volume",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "3 · Hitsounds Ribbon",
            target: TourTarget::RibbonAuditionPlayhead,
            side: CardSide::Below,
            title: "Audition, Object Guides & Playhead Follow + Center",
            body: "Toggle instant Audition on click, vertical Object lines under circles/sliders, Follow scroll, Center playhead lock, and Return on stop. Under the osu! keybinds preset, Follow + Center stays locked even while zooming, seeking, and editing.".into(),
            slug: "ext-10-audition-playhead",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "3 · Hitsounds Ribbon",
            target: TourTarget::RibbonSnap,
            side: CardSide::Below,
            title: "Beat Snap Slider, Custom Divisors & Objects Snap",
            body: "Slide through 1/1 to 1/16 snap stops or open the menu for triplets and custom divisors up to 1/64. Toggle Grid to Objects to snap hits directly onto hit circles, slider heads, repeats, and tails — even unsnapped ones.".into(),
            slug: "ext-11-snap-objects",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "3 · Hitsounds Ribbon",
            target: TourTarget::RibbonPanels,
            side: CardSide::Below,
            title: "Compact Mode & Workspace Zone Switches",
            body: "Compact toolbar condenses buttons into crisp icons for tight displays. The three panel buttons toggle the Left Inspector, collapse/restore the entire bottom Volume & Mixer drawer (remembering your last tab), and open the right Side Panel.".into(),
            slug: "ext-12-compact-zones",
            stage: TourStage::editor(true, true),
        },
        // Chapter 4: Shared Base & Timeline Deep Dive
        TourStep {
            chapter: "4 · Timeline & Base",
            target: TourTarget::BaseDiffStrip,
            side: CardSide::Below,
            title: "Shared Base & Multi-Difficulty Spreads",
            body: "Switch difficulties with one click on the strip. Enable Shared Base to capture a single master hitsound layer, view matched/missing/orphan counts per difficulty, and apply updates across the whole mapset in Base Studio… without mania HS diffs.".into(),
            slug: "ext-13-shared-base",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "4 · Timeline & Base",
            target: TourTarget::LanesHeader,
            side: CardSide::Right,
            title: "Lane Options, Multi-Select Reorder & + Add Lane",
            body: "Filter to Used only or search lanes by name via Lane options, or click + Add lane to bring in new samples. Ctrl/Shift-select multiple lanes to drag-reorder them together, and hover + Ctrl+Alt+Scroll to color tracks or folders.".into(),
            slug: "ext-14-lanes-header",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "4 · Timeline & Base",
            target: TourTarget::SongObjectsWave,
            side: CardSide::Below,
            title: "Song · Objects, Transients & W / E / R Editing",
            body: "Gameplay objects render over the full-height waveform with high-contrast Kick (orange), Snare (pink), and Hat (blue) transient markers. Click a slider head or tail to highlight just that circle in yellow, press W/E/R for additions, or flip Song vs. Drums stems (T).".into(),
            slug: "ext-15-song-waveform",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "4 · Timeline & Base",
            target: TourTarget::SliderSounds,
            side: CardSide::Below,
            title: "Osu!-Style Slider Sounds & Clickable Tick Picker",
            body: "Expand Slider sounds directly under Song · objects to see aligned beat grid lines and rounded slider tracks for Slide, Slide whistle, and Tick. Click any circular tick dot to switch its native set, choose custom index 2–8, or browse a custom audio file.".into(),
            slug: "ext-16-slider-sounds",
            stage: TourStage { mode: TourMode::Hitsounds, inspector: false, controller: false, mixer: false, browser_tab: None, slider_lanes: true },
        },
        TourStep {
            chapter: "4 · Timeline & Base",
            target: TourTarget::FolderAndTimeline,
            side: CardSide::Above,
            title: "Sample-Set Folders, Coloring & Grid Editing",
            body: "Normal, Soft, and Drum folders label their sample set right across the timeline lane and tint their band and uncolored child lanes when colored. Drag hits horizontally to re-time them, Alt-click to draw quickly, or drop audio files directly from your OS.".into(),
            slug: "ext-17-folders-grid",
            stage: TourStage::editor(false, false),
        },
        // Chapter 5: Inspector, Sample Editor & Map Preview
        TourStep {
            chapter: "5 · Inspector & Preview",
            target: TourTarget::LeftInspector,
            side: CardSide::Right,
            title: "Selection Card & Track Properties",
            body: "Review and edit everything about the active track or selected hits: sample set, additions, exact volume, custom index, track color swatch, and 'What plays here?' summaries so you always know what players will hear at any timestamp.".into(),
            slug: "ext-18-inspector-selection",
            stage: TourStage::editor(true, true),
        },
        TourStep {
            chapter: "5 · Inspector & Preview",
            target: TourTarget::LeftInspector,
            side: CardSide::Right,
            title: "Built-In Sample Editor & Map Preview",
            body: "Expand Sample & Routing to open the built-in Sample Editor (trim, fade, pitch/stretch, 3-band EQ, transient punch, compressor, and two-sample Layer B blending). Expand Map Preview to watch live gameplay with osu! default or custom skin playback.".into(),
            slug: "ext-19-sample-editor-preview",
            stage: TourStage::editor(true, true),
        },
        // Chapter 6: Volume, Mixer, Sample Browser & Status
        TourStep {
            chapter: "6 · Mix & Media",
            target: TourTarget::BottomDrawer,
            side: CardSide::Above,
            title: "Volume Controller: Per-Note Bars & Volume Line",
            body: "In Per-note mode, drag individual hit bars or box-select with smart transform handles to scale or tilt volumes. Flip to Line mode to paint continuous green-line volume curves that snap cleanly to objects and keep 5% slider-end mutes intact.".into(),
            slug: "ext-20-volume-lane",
            stage: TourStage::editor(false, true),
        },
        TourStep {
            chapter: "6 · Mix & Media",
            target: TourTarget::BottomDrawer,
            side: CardSide::Above,
            title: "Live Mixer: Faders, Meters & Audio FX",
            body: "Switch the bottom drawer to Mixer for channel strips with live peak meters, Mute/Solo buttons, typed dB entry (Shift-click resets to 0 dB), and per-lane FX slots to audition polished mixes right inside the editor.".into(),
            slug: "ext-21-mixer-strips",
            stage: TourStage { mode: TourMode::Hitsounds, inspector: false, controller: true, mixer: true, browser_tab: None, slider_lanes: false },
        },
        TourStep {
            chapter: "6 · Mix & Media",
            target: TourTarget::RightBrowser,
            side: CardSide::Left,
            title: "Media Browser, Installed Sample Packs & Pop-Out",
            body: "Your installed Hitsound and Drum Sample Packs load here automatically alongside your Hitsound Library and mapset files. Filter by role, slot, or pack, drag samples onto lanes, or press F3 to pop out the wide browser while keeping docked Media visible.".into(),
            slug: "ext-22-media-browser",
            stage: TourStage { mode: TourMode::Hitsounds, inspector: false, controller: true, mixer: false, browser_tab: Some("media"), slider_lanes: false },
        },
        TourStep {
            chapter: "6 · Mix & Media",
            target: TourTarget::RightBrowser,
            side: CardSide::Left,
            title: "Difficulty Coverage Audit & Spread Tools",
            body: "Switch the right panel to Difficulty to audit empty objects, missing hitsounds, and sets-merged markers, check your .osz upload-size budget, mute empty slider ends in one click, or launch Generate…, New…, and Copy….".into(),
            slug: "ext-23-difficulty-tab",
            stage: TourStage { mode: TourMode::Hitsounds, inspector: false, controller: true, mixer: false, browser_tab: Some("difficulty"), slider_lanes: false },
        },
        TourStep {
            chapter: "6 · Mix & Media",
            target: TourTarget::RightBrowser,
            side: CardSide::Left,
            title: "Undo History & Bookmarks Navigation",
            body: "Use the History tab to inspect every undoable edit and jump cleanly to any earlier state — including slider tick overrides and lane reorders. Use Bookmarks to jump directly to section markers across long maps.".into(),
            slug: "ext-24-history-bookmarks",
            stage: TourStage { mode: TourMode::Hitsounds, inspector: false, controller: true, mixer: false, browser_tab: Some("history"), slider_lanes: false },
        },
        TourStep {
            chapter: "6 · Mix & Media",
            target: TourTarget::OverviewAndStatus,
            side: CardSide::Above,
            title: "Objects Overview Mini-Map, Issue Jumper & Speeds",
            body: "Drag the mini-map to pan the entire song, step through or fix issues with ◀ ▶ Fix on the left, adjust horizontal zoom on the right, and click inline 25%–150% speed buttons with Keep Pitch to nail fast bursts accurately.".into(),
            slug: "ext-25-overview-status",
            stage: TourStage::editor(false, true),
        },
        // Chapter 7: Drums Mode Deep Dive
        TourStep {
            chapter: "7 · Drums Mode",
            target: TourTarget::RibbonDrumInstrument,
            side: CardSide::Below,
            title: "Drums Mode & VST3 Drum Instrument Slot",
            body: "Click Drums to switch into a dedicated drum-kit editor. On Windows, load any third-party VST3 drum instrument directly in this slot to trigger realistic multi-velocity kit audio live as you place hits on the osu! timeline.".into(),
            slug: "ext-26-drums-vst3",
            stage: TourStage::drums(),
        },
        TourStep {
            chapter: "7 · Drums Mode",
            target: TourTarget::RibbonModes,
            side: CardSide::Below,
            title: "Drum Map Setup, Community Pack Maps & Kit Actions",
            body: "Click the Kit icon inside the Drums pill (or click Drums while active) to open Drum Map Setup. Pick from built-in kits or installed community pack drum maps, rebuild maps automatically from a live VST3 kit, or bounce a custom hitsound pack.".into(),
            slug: "ext-27-drums-setup",
            stage: TourStage::drums(),
        },
        TourStep {
            chapter: "7 · Drums Mode",
            target: TourTarget::FolderAndTimeline,
            side: CardSide::Above,
            title: "Drums Timeline, Instrument Colors & AI Drum Stems",
            body: "Each row maps a musical drum piece (Kick, Snare, Hats, Toms, Cymbals) straight to an osu! hitsound slot. Ctrl+Alt+Scroll any row to customize its instrument color, and separate AI drum stems (+ Stem) to transcribe real drummers accurately.".into(),
            slug: "ext-28-drums-timeline",
            stage: TourStage::drums(),
        },
        // Chapter 8: Keysounds Piano Roll Deep Dive
        TourStep {
            chapter: "8 · Keysounds Piano Roll",
            target: TourTarget::RibbonKeysoundInstrument,
            side: CardSide::Below,
            title: "Keysounds Instrument Picker (Synth, SoundFont & VST3)",
            body: "Switch to Keysounds to compose melodic keysounds on a full piano roll aligned to your beatmap. Load the built-in synth, a SoundFont (.sf2), or a Windows VST3 synth instrument right from the toolbar — dawsu! remembers your instrument state across sessions.".into(),
            slug: "ext-29-keysounds-instrument",
            stage: TourStage::keysounds(),
        },
        TourStep {
            chapter: "8 · Keysounds Piano Roll",
            target: TourTarget::RibbonTools,
            side: CardSide::Below,
            title: "Key Editor Tools: Select (1), Scissor (2), Pencil (3) & Erase (4)",
            body: "Use Select (1) to move and resize notes, Scissor (2) to split notes cleanly (hold Alt for repeated grid cuts), Pencil (3) to draw new pitches, and Erase (4) to remove notes. All shortcuts stay responsive while playing.".into(),
            slug: "ext-30-keysounds-tools",
            stage: TourStage::keysounds(),
        },
        TourStep {
            chapter: "8 · Keysounds Piano Roll",
            target: TourTarget::RibbonKeysoundToggles,
            side: CardSide::Below,
            title: "Ghost Notes, Musical Typing (Alt+K) & Chord Check",
            body: "Turn on Ghosts to see notes from other keysound tracks faintly behind the active track, and enable Musical Typing (Alt+K) to play and sustain notes directly from your computer keyboard while the song plays.".into(),
            slug: "ext-31-keysounds-ghosts-typing",
            stage: TourStage::keysounds(),
        },
        TourStep {
            chapter: "8 · Keysounds Piano Roll",
            target: TourTarget::KeysoundRoll,
            side: CardSide::Above,
            title: "Live Recording, MIDI Import & Export to Hitsounds",
            body: "Arm Tap or MIDI recording to capture live phrases with growing note bars, import .mid files or osu!mania diffs, shape per-note velocities, and click Export to Hitsounds to bounce clean .wav files directly onto your mapset.".into(),
            slug: "ext-32-keysounds-roll-export",
            stage: TourStage::keysounds(),
        },
    ]
}
