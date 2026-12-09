# Feature coverage and verification ledger

Checkpoint: **v1.8.0-alpha.2** (audited against `main` `8af5202`, 2026-12-09). Desktop app: pure-Rust `dawsu-native` (`apps/native`, `eframe`/`egui` `0.37.0`) over 17 workspace crates plus `apps/ui-workbench` and `native/vst3-host`.

> [!NOTE]
> Automated verification runs via `node tools/verify-handoff.mjs --auto` (Rust formatting, zero-warning Clippy, full `cargo test --workspace --locked` including 42 headless `egui_kittest` smoke modules in `apps/native/src/smoke_tests/`, default and `--no-default-features` native builds, and Node tool tests) plus pinned `tools/lazer-oracle` (`ppy.osu.Game` `2026.1026.0`). Real OS audio output, third-party VST3/MIDI hardware, live osu! client interop, and macOS/Linux runtime checks are tracked separately and never claimed by automated tests.

## Shipped in v1.8.0-alpha.2 (and current `main`)

- **Core timeline & navigation:** Real `.osu` / `.osz` intake and OS drag-and-drop, built-in practice mapset, `osu!.db`-cached Songs browser, seven tools, multi-lane selection/editing, undo/redo across save, snap/custom divisors, frequency-coloured waveform, **Skin sounds only** audition, pitch-preserving `25%`–`150%` playback, live tap recording (`A–;` when armed, `Alt+K` Musical Typing, hardware MIDI), `Ctrl+G` jump and modding timestamp copy, **What plays here?** summary, 1-click **Mute empty slider ends**, docked/detached **Map preview**, and read-only **Mapset Overview** (`F2`).
- **Multi-diff & output:** Shared Base Layer with async scan cache, Reference Guide, Sets-merged markers, per-difficulty lane rules, and green-line-only volume curves; reusable `.dawsuset` Sound Sets; Export Review with coverage bars, `Listen`, line-by-line `.osu` diff preview, Bancho `.osz` upload-size budget bar, default-sound copy prompts, RC sample checks/auto-fix, 4-part pre-write read-back verification, safe stale-mix cleanup, and `File › Export .osz…`.
- **Drums, Mixer FX, Stems & Keysounds:** Drums view with 11 built-in drum maps, `.drm`/`.nka`/`.dawsudrum` import, live VST3 drum hosting, interactive **Rebuild from instrument** (including Cradle/GGD state parsing), and two-pane VST3 Sample Editor + velocity-tier bounce; bottom Mixer with per-strip VST3 insert effects (weighted-DAG PDC, A/B bank, single-window swap + pin); optional on-demand local CPU HT-Demucs drum stem separation (listening aid only); inline Keysounds Piano Roll with pure-Rust `.sf2`/`.sfz` sampler + VST3 + live MIDI + sustain pedal (CC64) + chord checks.
- **Integration & reliability:** osu!stable and osu!lazer client link + live reload + reload-after-Save, crash recovery + autosave + logging, and SHA-256 verified GitHub Releases auto-updates.

## Still open / out of scope

- **Open product items:** Wiring `dawsu-hitsounding::integrity` into Mapset Overview health badges and Import Master HS; live pre-modding Ranking Criteria checks + Mapset Verifier loopback trigger in the Difficulty panel; automated MP3/OGG priming parity tests against `tools/lazer-oracle --audio`; licensed starter sound packs and online map search.
- **Open verification:** Formal human ear & feel listening passes, third-party VST3/ASIO/MIDI hardware matrix, live osu!stable/lazer reload matrix, and macOS/Linux build + runtime verification.
- **Out of scope (osu! Ranking Criteria):** Automated hitsound placement is forbidden by osu! Ranking Criteria and intentionally omitted; drum stem separation stays a listening aid only.

## Capability ledger (F001–F088)

Status legend: **Shipped (auto)** = implemented and covered by Rust + headless `egui_kittest` tests; **Shipped (manual open)** = implemented with automated coverage, real OS/hardware/listening check still open; **Partial** = core built, listed gap remains; **Removed** = intentionally removed per osu! RC.

| ID | Area | Capability | Status & evidence |
| --- | --- | --- | --- |
| F001 | Map files | Open `.osu`; OS drag-and-drop `.osu`/`.osz`/folder/audio | **Shipped (manual open)** — Native `rfd` picker + OS drop handlers (`start_drop.rs`, `timeline_dnd.rs`, `ux_wave1.rs` smoke tests). Live OS Explorer drop check open. |
| F002 | Map files | Recent maps | **Shipped (auto)** — Persisted recent list on Start screen with restart and reopen tests (`start.rs`, `smoke_tests/`). |
| F003 | Map files | Import `.osz` | **Shipped (auto)** — Safe extraction via picker or launch arg/drop without mutating the source archive (`dawsu-osu-format::osz`, `app_save_io/open.rs`). |
| F004 | Map files | New hitsound diff | **Shipped (auto)** — Creates blank `[Hitsounds]` diff with `BeatmapID: 0` via reviewed output plan; original siblings stay byte-identical. |
| F005 | Map files | Revert mapset to original (and Undo revert) | **Shipped (manual open)** — Captures pre-edit mapset snapshot and restores with confirmation + Undo revert (`revert.rs`, `original_snapshot`). Expanded smoke check open. |
| F006 | Map files | Open map / hitsound / project folder | **Shipped (manual open)** — Launches OS file manager with safe verbatim-prefix stripping (`dawsu_foundation::path::plain_os_path`); macOS/Linux open-folder verification open. |
| F007 | Map files | Live sample folder watching | **Shipped (auto)** — `sample_watch.rs` detects added samples as new lanes without breaking undo/redo or open edits. |
| F008 | Map files | Difficulty switcher with unsaved-edit protection | **Shipped (auto)** — Prompts Save / Discard / Cancel, refuses stale saves when externally edited, and updates Mapset Overview (`F2`). |
| F009 | osu! link | Open map from osu! (stable / lazer external edit) | **Shipped (manual open)** — `File › Open from osu!` reads Mapping Tools IPC (`\\.\pipe\mtipc`), osu!lazer external-edit mounts, or osu!stable window titles matched against Songs (`osu_link.rs`). Multi-version client pass open. |
| F010 | osu! link | Live reload when osu! editor saves | **Shipped (auto)** — Debounced `osu_watch.rs` auto-reloads when clean, prompts when dirty, and ignores dawsu!'s own writes. |
| F011 | osu! link | Reload osu! editor after Save | **Shipped (manual open)** — `osu_link.rs` sends `Ctrl+L` + `Enter` to matched osu!stable windows on Windows and shows Finish toast for osu!lazer mounts. Live client pass open. |
| F012 | Lanes | Sample lanes (hitnormal, whistle, finish, clap; default first) | **Shipped (manual open)** — Default osu! sounds + numbered map samples mixed accurately in `dawsu-audio`; physical listening pass open. |
| F013 | Lanes | Sample-set folders (Normal, Soft, Drum) with M/S & reorder | **Shipped (auto)** — Collapsible, reorderable group folders with group Mute/Solo persisted per difficulty (`folder_dnd.rs`, `lanes.rs`). |
| F014 | Lanes | Numbered sample layers (`+` on a lane) | **Shipped (auto)** — Allocates next free non-reserved index across sibling diffs without overwriting existing files. |
| F015 | Lanes | Add, delete, rename, reorder, colour & filter lanes | **Shipped (auto)** — Context menu, multi-lane selection, persistent labels/colours (`color_popover.rs`), and hideable lane names. |
| F016 | Lanes | Active lane & sample replacement (browser, picker, drop) | **Shipped (manual open)** — Media browser preview/drag, picker replacement, and drum-lane inspector replacement; physical listening open. |
| F017 | Lanes | Mute, solo, audition per lane & Song audio row | **Shipped (manual open)** — Per-lane and multi-selected M/S, Song M/S, and **Skin sounds only** audition mode; physical listening open. |
| F018 | Lanes | Collapse sample layers | **Shipped (auto)** — Collapses numbered layers with preview expansion persisted per difficulty. |
| F019 | Lanes | Used-only lane filter | **Shipped (auto)** — Filters visible lanes while preserving underlying `scene_row` editing identities. |
| F020 | Hit editing | Seven tools (Select, Grab, Draw, Erase, Mute, Ramp, Range) | **Shipped (auto)** — Full tool set, right-click quick tool picker, hold-key quasimodes (`quasimode.rs`), and custom tool cursors. |
| F021 | Hit editing | Cut, copy, paste at playhead, duplicate, delete, select all | **Shipped (auto)** — Covered by `dawsu-editor-composer` and `dawsu-application` undo/redo and tempo-boundary tests. |
| F022 | Hit editing | Quantize, repeat, edit range, scale by volume | **Shipped (auto)** — Modal batch dialogs (`edit_dialogs.rs`) with single-step undo and range boundary checks. |
| F023 | Hit editing | Insert volume for new hits | **Shipped (auto)** — Ribbon Insert Volume control applied per newly placed hit with clean undo. |
| F024 | Hit editing | Protect hitnormals from deletion | **Shipped (auto)** — Guards hitnormals across Delete, Erase, and Draw; toggleable in preferences. |
| F025 | Hit editing | Slider body sounds & 1-click Mute empty slider ends | **Shipped (manual open)** — Per-node slide/tick/whistle/volume editing plus Wave 2 1-click **Mute empty slider ends** (5% green lines, single Undo, `slider_end_mute.rs`). Listening open. |
| F026 | Hit editing | Undo, redo & History panel | **Shipped (auto)** — Survives save; inspectable in Right Zone `History` tab. |
| F027 | Hit editing | Automated hit placement | **Removed** — Forbidden by osu! Ranking Criteria; enforced in `crates/dawsu-application/tests/architecture.rs`. Optional local CPU HT-Demucs stem separation remains a listening aid only. |
| F028 | Hit editing | Live lane play (keyboard, Musical Typing, MIDI) | **Shipped (manual open)** — Home-row `A–;` when tap-record armed or `Alt+K` Musical Typing active (`input.rs`), plus hardware MIDI input; physical latency/listening pass open. |
| F029 | Hit editing | Tap recording as one undo step | **Shipped (auto)** — Transport Record pill captures snapped keyboard/MIDI taps into one `"Record taps"` undo step (`midi_record.rs`, `ux_wave1.rs`). |
| F030 | Navigation | Snap on/off and modes (Grid, Grid relative, Objects) | **Shipped (auto)** — Covered in `snap.rs` and timeline smoke tests; trackpad feel check open. |
| F031 | Navigation | Beat divisions (`1/n`, custom divisors, `2/1`–`4/1`) | **Shipped (auto)** — Straight, triplet, custom divisors (`1/5`, `1/7`, etc.), and multi-beat divisions. |
| F032 | Navigation | Zoom, Fit, and Follow playback (3-state) | **Shipped (auto)** — Corner zoom/lane-height sliders, pointer-anchored zoom, and 3-state Follow (`Off` / `Active` / `Suspended`) + Center toggle (`follow_ui.rs`). |
| F033 | Navigation | Overview strip | **Shipped (auto)** — Full-song hit distribution bar with drag navigation and `RenderCache` points-fingerprint guarding. |
| F034 | Navigation | Bookmarks with labels | **Shipped (auto)** — Ruler flags (`bookmark_pins.rs`) and Right Zone `Bookmarks` tab with rename/jump/delete. |
| F035 | Navigation | L/R locators and cycle/skip region | **Shipped (auto)** — Forward loop and reverse skip ranges on ruler with sample-accurate audio wrap (`cycle_ruler.rs`). |
| F036 | Navigation | Editor-only time signatures | **Shipped (auto)** — Per-bar signatures persisted in editor project without altering `.osu` bytes (`time_sig.rs`). |
| F037 | Navigation | Object lines, warning markers, Sets merged & Reference Guide | **Shipped (auto)** — Vertical hit-object guides, output warning pins, Shared Base Reference Guide (`timeline_guide.rs`), and Sets-merged markers (`timeline_merges.rs`). |
| F038 | Navigation | `Z`/`V` endpoints & `Ctrl+G` timestamp jump/copy | **Shipped (auto)** — `Z`/`V` single/double-press jumps, `Ctrl+G` playhead jump, and top-bar modding timestamp copy (`00:42:123 (1,2) -`). |
| F039 | Navigation | Snap colouring | **Shipped (auto)** — osu! divisor colours on ruler and hit grid; suppressed in Objects snap mode. |
| F040 | Navigation | Transport readout (time, bar.beat.tick, BPM, meter, snap) | **Shipped (auto)** — Centered top-bar transport (`transport.rs`, `presentation::musical_position_text`). |
| F041 | Navigation | Collapsible 3-Zone workspace & Drums/Keysounds/Overview views | **Shipped (auto)** — Collapsible Left Inspector, bottom Volume/Mixer, Right Zone (`Media | History | Bookmarks | Difficulty`), compact toolbar toggle, and `F2` Mapset Overview (`overview_screen.rs`). |
| F042 | Navigation | Map preview (docked or detached window) | **Shipped (manual open)** — Circles, combo numbers, approach circles, sliders, ticks, spinners, and follow points matching osu!lazer stacking (`preview.rs`, `560×440` detached viewport). Skin/visual polish check open. |
| F043 | Volume | Volume controller (one bar per circle or slider node) | **Shipped (auto)** — Shared moment bars with 0/50/100 guides and hover value bubbles (`volume_bubble.rs`). |
| F044 | Volume | Drag, Alt-paint, Shift/Ramp & Ctrl-spread gestures | **Shipped (auto)** — Relative multiselect, Alt-drag paint, Ctrl-drag spread/squeeze, and single-step undo (`volume_handles.rs`). |
| F045 | Volume | Ramp shapes (Linear, Ease in, Ease out, S-curve) | **Shipped (auto)** — Live preview curve and single-step undo commit. |
| F046 | Volume | Volume colours on hits (blue → purple → red) | **Shipped (auto)** — `theme::volume_colour` shared by hit diamonds and volume bars. |
| F047 | Volume | Selection card & "What plays here?" playback summary | **Shipped (auto)** — Relative/set-all volume, start-time shift, batch scale, and Wave 2 resolved sample playback card (`inspector_playback_summary.rs`). |
| F048 | Output | Safe `.osu` Save with external backup & read-back verify | **Shipped (auto)** — Atomic `safe_write`, backups outside mapset (`%LOCALAPPDATA%\dawsu-rs`), stale-edit refusal, and 4-part read-back check (`dawsu-export::verify`). |
| F049 | Output | Volume floor on save (changed hits written at >= 5%) | **Shipped (auto)** — Untouched lower-volume lines preserved byte-for-byte. |
| F050 | Output | HS difficulty mode (`[Hitsounds]`) | **Shipped (auto)** — Loose-hit circle ownership, digest-checked cleanup, and byte-stable reopen/resave. |
| F051 | Output | Mixed sample indexes & sets on one object | **Shipped (auto)** — Native combinations first; offline WAV/OGG mixdown (`dawsu-export::mixdown`, `mix_index`) only when needed, preserving sibling index reservations. |
| F052 | Output | Output problems, warning badge & Next problem (`F8`) | **Shipped (auto)** — Typed diagnostics in Difficulty tab and ruler markers; unsavable edits block write cleanly. |
| F053 | Output | Generate hitsound diff & Export Review | **Shipped (auto)** — Coverage bars, `Listen` preview, section-scoped `.osu` diff (`dawsu-export::osu_diff`), default-sound copy prompts, and Bancho `.osz` budget bar (`budget_bar.rs`). |
| F054 | Output | Export settings: merge rules, presets & stale-mix cleanup | **Shipped (auto)** — Per-diff pairing, slot priority, v1 JSON import/export, 16-bit/32-bit WAV or OGG output, and safe background cleanup of unused mixes. |
| F055 | Output | Copy hitsounds & `File › Export .osz…` | **Shipped (auto)** — Multi-target Copy with storyboard preservation/collision reporting, plus direct `.osz` packaging with unsaved-changes prompt (`app_save_io/osz_export.rs`, `export_osz.rs`). |
| F056 | Sound sets | Save & place `.dawsuset` sound sets | **Shipped (auto)** — Domain engine in `dawsu-sound-sets` and dialogs in `apps/native/src/sound_sets.rs`. |
| F057 | Sound sets | Role-preserving snapshots in the mapset | **Shipped (auto)** — Collision-safe snapshot planning, reuse, and library update prompts (`dawsu-sound-sets::placement`). |
| F058 | Sound sets | Sound sets access from lane/track controls | **Shipped (auto)** — Place/Save/Placement actions wired via `inspector_track_header.rs` and `sound_sets.rs`. |
| F059 | Drums | Drum Map Setup & 11 built-in presets (`.dawsudrum`, `.drm`, `.nka`) | **Shipped (auto)** — 11 built-in drum map presets in `crates/dawsu-hitsounding/drum-map-presets/`, custom sample presets, and `drum_setup.rs` / `drum_setup_presets.rs`. |
| F060 | Drums | Rebuild drum map from instrument (VST3 notes / Cradle-GGD state) | **Shipped (manual open)** — Live VST3 note-name & Cradle/GGD state parser (`drums_cradle.rs`) plus interactive checklist modal (`drum_rebuild_dialog.rs`). Live plugin matrix check open. |
| F061 | Drums | Drum VST3 instrument hosting | **Shipped (manual open)** — External C++17 VST3 sidecar (`native/vst3-host`) with editor window, state persistence, and deadlock-free z-order (`PR #269`). `.sf2` drum kits remain open. |
| F062 | Drums | Live Drums VST3 playback & per-lane bypass | **Shipped (manual open)** — Channel 10 MIDI routing during playback and audition; third-party kit listening pass open. |
| F063 | Drums | Render drums to WAV & two-pane Sample Editor | **Shipped (manual open)** — Velocity-tier/exact bounce with two-pane gain/trim/fade/normalization editor (`vst3_pack_editor.rs`) and `.osz` budget readout. Hash-checked render cache open. |
| F064 | Playback | Transport controls (play, stop, home, jump L/R) | **Shipped (auto)** — Top-bar transport and `Numpad 0` / `Home` / `X` / `C` shortcuts. |
| F065 | Playback | Pitch-preserving playback speed (`25%`–`150%`) | **Shipped (manual open)** — `signalsmith-stretch` in `dawsu-audio::stretcher`; offline pitch tests pass, physical listening open. |
| F066 | Playback | Return on stop & Start playing from | **Shipped (auto)** — Cursor, Left locator, Selection, or Selection-or-left-locator with preserved return point. |
| F067 | Playback | Song volume, mute & offset (editor-only) | **Shipped (auto)** — Persisted per project without modifying `.osu` timing points. |
| F068 | Playback | Global volume floor (`>= 20%`) | **Shipped (auto)** — Master gain clamped at load and edit time (`>= 20%`). |
| F069 | Playback | Frequency-coloured song waveform & collapsible divider | **Shipped (auto)** — Bass/mid/treble colouring on timeline and overview strip with toggleable visibility. |
| F070 | Start | Start screen, Ready checklist & practice mapset | **Shipped (auto)** — Recent maps, Songs search, 4-step Ready bar, crash recovery restore, and two-diff built-in practice mapset (`start.rs`). |
| F071 | Chrome | Responsive ribbon, `Focus`/`Studio` presets & top bar | **Shipped (auto)** — Edge-pinned 3-region ribbon (`ribbon.rs`), `Focus`/`Studio` toolbar presets (`workspace_preset.rs`), compact mode toggle, and narrow-width menu folding (`top_bar.rs`). |
| F072 | Chrome | Grouped menus, `Kit ▾` menu, icons, shortcuts & switches | **Shipped (auto)** — `menus.rs` and `menus_data.rs` with grouped submenus, Drum VST3 `Kit ▾` menu (`drums.rs`), keyboard navigation, and busy-state gating (`ux_wave3.rs`). |
| F073 | Chrome | Top-bar map chip with full path hover & ellipsis | **Shipped (auto)** — `header.rs` + `top_bar.rs` adaptive width floor. |
| F074 | Shortcuts | DAW-like & osu! key presets + Command Palette (`Ctrl+K`) | **Shipped (auto)** — Full preset parity, `Ctrl+K` fuzzy command search (`palette.rs`), and range/lane navigation chords. |
| F075 | Shortcuts | First-launch preset choice | **Shipped (auto)** — Persisted onboarding choice on empty profiles. |
| F076 | Shortcuts | Shortcut customisation & `.dawsukeys` import/export | **Shipped (auto)** — Rebinding, conflict detection, and v1 `.dawsukeys` round-trip (`dawsu-editor`). |
| F077 | Prefs | Songs folder & fast `osu!.db` index | **Shipped (auto)** — Background `dawsu-songs` indexing and Search/Filter/Sort on Start screen. |
| F078 | Prefs | Audio output (WASAPI, DirectSound, MME; opt-in ASIO) & Mixer VST3 FX | **Shipped (manual open)** — Windows backends + per-strip VST3 insert effects (`mixer_fx.rs`, `dawsu-audio::fx_graph`, weighted-DAG PDC, A/B bank, single-window swap/pin). Hardware latency/ASIO/listening pass open. |
| F079 | Prefs | Media Pool browser with filters, tags & preview | **Shipped (auto)** — Right Zone `Media` tab (`browser.rs`, `dawsu-media-pool`) with cached 60 Hz queries and lazy drag payloads. |
| F080 | Prefs | Colour schemes (6 built-in, Obsidian default) & 9 Custom Colors rows | **Shipped (auto)** — `schemes.rs` with WCAG 4.5:1 text contrast verification across all 6 schemes. |
| F081 | Prefs | Legacy `preferences.json` migration on first start | **Shipped (auto)** — Imports prior user settings cleanly without touching original files. |
| F082 | Help | `F1` searchable shortcut & mouse reference | **Shipped (auto)** — Searches the live `CommandCatalog` and documented timeline gestures. |
| F083 | Help | Quick Start tour & live hover Hint Bar | **Shipped (auto)** — `quick_start.rs`, Start screen Ready checklist, and zone-aware status bar hints (`ux_hints.rs`). |
| F084 | Help | GitHub Releases updater with SHA-256 verification | **Shipped (manual open)** — `dawsu-updater` verifies `SHA256SUMS.txt` and stages portable/installer updates on Windows. macOS/Linux updater checks open. |
| F085 | Compat | Editor project files (layout, loose hits, sound-set links, HS mode, locators, offset, time sigs) | **Shipped (auto)** — Full round-trip with digest-checked circle ownership and legacy migration tests. |
| F086 | Compat | `.dawsukeys` keybinding files | **Shipped (auto)** — C# v1 format round-trip with alias resolution and conflict handling. |
| F087 | Compat | `.dawsuks` Keysound projects | **Shipped (auto)** — Atomic save/load with external-edit conflict refusal (`keysound_session.rs`). Legacy C# fixture check open. |
| F088 | Compat | `.dawsudrum` drum maps & deduplicated sample presets | **Shipped (auto)** — Audio-free `.dawsudrum` maps plus deduplicated sample presets under `drum-maps/sample-presets/`. |

## Keysound workflow acceptance (K01–K07)

Inline Keysounds mode draws the piano roll under the shared timeline ruler, overview, and velocity lane (`apps/native/src/roll.rs`, `keysounds.rs`, `dawsu-keysounding`), with pure-Rust `.sf2`/`.sfz` playback/bounce, VST3 instruments, sustain pedal (CC64), chord conflict checks, and Bancho `.osz` bounce gauge. End-to-end human acceptance passes remain pending for each workflow below:

| ID | Workflow | Acceptance check (human pass pending) |
| --- | --- | --- |
| K01 | Project and tracks | Create a project from a copied difficulty, rename/delete tracks, change time signature, reopen, and verify original map bytes stay untouched. |
| K02 | Piano roll | Draw, split, glue, resize, transpose, copy, and quantize notes against visible reference objects; verify undo/redo and exact note timing/pitch. |
| K03 | Note input | Import multitrack MIDI (including CC64 sustain and velocity), record from a hardware MIDI keyboard, and enter notes via Musical Typing (`Alt+K`). |
| K04 | Instruments | Audition pure-Rust `.sf2`/`.sfz` and VST3 instruments on separate tracks, open plugin UI, save, reopen, and verify audible output. |
| K05 | Gameplay sync | Preview a selection with matched and unmatched notes, apply sync, and confirm chord/off-snap flags match generated assignments. |
| K06 | Generation and export | Bounce deduplicated keysounds within the `.osz` gauge, export, reopen the archive, and verify synced WAVs and untouched original bytes. |
| K07 | Playback | Play song + live instrument part with seek and cycle wrap; listen for alignment and stop/return behaviour. |

## Release-readiness manual verification gates

Automated checks run via `node tools/verify-handoff.mjs --auto` and `tools/lazer-oracle`. Record build commit SHA, OS, copied fixture, and observed result when running these manual gates:

| Gate | Required manual evidence |
| --- | --- |
| Manual editing & output | Edit, save, generate, copy, and `.osz`-export a copied mapset; verify backups, stale-target refusal, rollback, and byte-identical untouched lines. |
| Audio & Mixer FX listening | Audition dry playback, `25%`–`150%` stretch, Skin-only mode, and per-strip VST3 inserts (bypass, A/B, PDC alignment, difficulty-switch tails) on real speakers/headphones. |
| Drums, Keysounds & MIDI | Complete K01–K07 and live Drum VST3 rebuild/playback/bounce with real third-party plugins and a hardware MIDI controller. |
| Local drum stems | Run on-demand CPU HT-Demucs separation on a copied song, verify SHA-256 download, alignment, cancellation, and `T` Song/Stem toggle (listening aid only). |
| osu! client link | Exercise Open from osu!, live external-edit reload, and Reload after Save against live osu!stable and osu!lazer builds. |
| Distribution & platforms | Install/launch from a path with spaces, test SHA-256 updater relaunch, and record macOS/Linux build and runtime checks once opened. |
