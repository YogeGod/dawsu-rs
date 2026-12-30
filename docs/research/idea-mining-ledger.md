# Idea mining ledger

| Source | Tactic | Decision | Where / why |
|---|---|---|---|
| SRC-2026-12-05-1 T1 | One master hitsound source kept outside the `.osu` spread, one lane per sound, per-diff overrides to thin lowdiffs | exists | built: Shared Base in `%LOCALAPPDATA%` (docs/wiki/FAQ.md:15); per-diff overrides (docs/wiki/Shared-Base-and-Export.md:21) |
| SRC-2026-12-05-1 T2 | Multi-diff apply shows matched/unmatched per target, why a hit missed, ms leniency, Overwrite-only-defined vs Replace-all, A/B listen before writing | exists | built: docs/wiki/Shared-Base-and-Export.md:62-63 (Listen, coverage strip); crates/dawsu-hitsounding/src/copy.rs:173 (leniency); OverwriteOnlyDefined docs/plans/2026-12-04-p3-03-cross-diff-integrity.md:123; per-moment reasons R-P3-01-S1 (done) |
| SRC-2026-12-05-1 T3 | Slider head, repeats and tail as separate editable parts (no all-parts-at-once toggles), separate body sounds, explicit slider-end samplesets | exists | built: each slider node is its own moment crates/dawsu-hitsounding/src/model.rs:57-58; body sounds in Inspector docs/wiki/First-Project.md:48; explicit slider-end sets .claude/rules/osu-format-rc.md:9 |
| SRC-2026-12-05-1 T4 | Keep 5% muted slider/spinner ends through bulk volume edits and diff copies | exists | built: .claude/rules/osu-format-rc.md:8; docs/wiki/Shared-Base-and-Export.md:55 |
| SRC-2026-12-05-1 T5 | Compile per-hit volumes and ramps into the fewest green lines, never two on one timestamp | exists | partial: rule .claude/rules/osu-format-rc.md:7; rasterizer crates/dawsu-hitsounding/src/volume_raster.rs:1 (PL-P3-05, partial 3/10) |
| SRC-2026-12-05-1 T6 | 0 ms preview: audio-device sample clock, MP3 priming stripped like osu! | exists | built: roadmap-tasks.json P1-02 "FIX-01" passes; crates/dawsu-audio/src/decode.rs:108 (gapless decode) |
| SRC-2026-12-05-1 T7 | Untouched lines byte-identical, backups outside the mapset, read-back check before write, full undo | exists | built: .claude/rules/osu-format-rc.md:6; docs/wiki/FAQ.md:15,39 |
| SRC-2026-12-05-1 T8 | Dry-run review before removing unused samples | exists | built: docs/wiki/Shared-Base-and-Export.md:64 |
| SRC-2026-12-05-1 T9 | Sample checks: duration >=25 ms, peak delay <=5 ms, exact 44-byte blank WAV, tiny files | exists | built: crates/dawsu-application/src/sample_checks.rs:12-18,33-44 |
| SRC-2026-12-05-1 T10 | Remaining live RC checks: MP3 hitsound ban, stereo imbalance, active objects <=10-20% volume, long unhitsounded stretches, leftover `[Hitsounds]` diff, length-scaled upload budget, mania chord duplicates, taiko finisher snap limits | exists | planned only: PL-P5-01 (idea), list at docs/research/polish-manifesto-and-roadmap.md:300-304. SampleHealthIssue has none of these (sample_checks.rs:33-44); crates/dawsu-application/tests/mv_cases.rs:1-3 is an offline Mapset Verifier oracle harness, not a live check |
| SRC-2026-12-05-1 T11 | Two checks missing from the P5-01 list: storyboard samples that replace active hitsounds (std), and +-1-2 ms snap consistency of hitsounds/keysound chords | queue | Not in polish-manifesto-and-roadmap.md:300-304; proposed scope note on PL-P5-01 (plan edit), scratch list (not in repo) |
| SRC-2026-12-05-1 T12 | Stable <-> lazer round-trip: never reset Soft/Drum green lines to Normal, v128 files readable by stable, no lazer-only named banks emitted | exists | planned only: PL-P5-02 (idea; sources this doc + polish-manifesto-and-roadmap.md:323); today lazer bank names are read as numbers (crates/dawsu-hitsounding/src/decompile.rs:185) and fixture tests/fixtures/save-pack/synthetic/v128-lazer-style.osu exists |
| SRC-2026-12-05-1 T13 | Survive lazer's temporary Edit-externally folder (no broken sample paths after it closes) | exists | partial: detection crates/dawsu-application/src/osu_link.rs:113; resilience planned polish-manifesto-and-roadmap.md:324 (PL-P5-02) |
| SRC-2026-12-05-1 T14 | Native Windows, macOS and Linux builds | exists | planned only: PL-PORT-MACLINUX (idea) |
| SRC-2026-12-05-1 T15 | Show sampleset, addition, index and volume on every hit | exists | built: lanes grouped by set + Inspector docs/wiki/First-Project.md:33,48; volume bar per object docs/FEATURE-COVERAGE.md:72 (F043) |
| SRC-2026-12-05-1 T16 | osu! editor control preset; timeline-first layout with side drawers hidden by default | exists | built: apps/native/src/prefs.rs:543; roadmap-tasks.json P2-02 (side panel closed by default) passes |
| SRC-2026-12-05-1 T17 | One unmistakable multi-diff workflow, no duplicated Copy/Base/Export entry points | exists | built: PL-P3-01 (built); roadmap-tasks.json P3-01 passes |
| SRC-2026-12-05-1 T18 | Fast capture: tap lanes live from keyboard or MIDI pads | exists | built: docs/wiki/First-Project.md:38; apps/native/src/keysound_keys.rs:3; Drums gap tracked as PL-FINDING-4 |
| SRC-2026-12-05-1 T19 | Reusable genre sample kits | exists | built: crates/dawsu-hitsounding/src/sound_sets.rs:18 (`.dawsuset`); drum map presets docs/wiki/Drums-Stems-and-Keysounds.md:11 (PL-I129, built) |
| SRC-2026-12-05-1 T20 | Velocity-tiered bounce to canonical osu! names + single-index co-occurrence packer within the .osz budget | exists | planned only: PL-P4-01 and PL-P4-02 (idea) |
| SRC-2026-12-05-1 T21 | Stem separation only as a listening aid; no automated hit placement (2026 RC AI policy) | exists | built: CLAUDE.md guardrail 2; docs/FEATURE-COVERAGE.md:56 (F027 removed); roadmap-tasks.json P1-01 passes |
| SRC-2026-12-05-1 T22 | Keep gameplay objects locked while hitsounding a playable diff (lazer #34474) | exists | built: plain compile never creates or moves objects; a hit with no object is a NoObject problem (crates/dawsu-hitsounding/src/compile.rs:46; hs.rs:4) |
| SRC-2026-12-05-1 T23 | FAQ says what `+ Stem` does and does not do, with respect to the RC AI policy | easy-win | docs/wiki/FAQ.md:41-43 covers privacy only; add one paragraph (scratch list, not in repo) |
| SRC-2026-12-05-1 T24 | Remind mappers to keep the temporary `[Hitsounds]` diff out of the upload (Mapset Verifier flags it) | easy-win | No wiki page says it (grep docs/wiki), while docs/wiki/First-Project.md:14-15 tells users to start one; bullet after docs/wiki/Shared-Base-and-Export.md:64 (scratch list, not in repo). Live check is PL-P5-01 (T10) |
| SRC-2026-12-05-1 T25 | Skin-safe sound allocation tips: no kicks on whistle, leave default hitnormals alone, cymbals on finish | easy-win | Not in docs/wiki; tip at end of docs/wiki/First-Project.md section 3 (scratch list, not in repo) |
| SRC-2026-12-05-1 T26 | UI copy in plain mapper register: no marketing filler ("seamless", "supercharge", "game-changer") | easy-win | Stated in research only (docs/research/polish-manifesto-and-roadmap.md:43); the loaded rule .claude/rules/egui-ui.md:7 bans UI-system jargon only. Promote it into that line (scratch list, not in repo) |
| SRC-2026-12-05-1 T27 | Spell out colliding acronyms in UI (SB = Slider Break vs Storyboard; SV = Slider vs Scroll Velocity) | easy-win | Not in any rule; same edit as T26, .claude/rules/egui-ui.md:7 (scratch list, not in repo) |
| SRC-2026-12-05-1 T28 | Audition as a player with "Ignore beatmap hitsounds" on (skin sounds only) to check skin-fallback safety | queue | Goal named in polish-manifesto-and-roadmap.md:16, but no task, plan or code (grep "ignore beatmap", "skin only"); proposed K task, scratch list (not in repo) |
| SRC-2026-12-05-1 T29 | Copy a modding timestamp `mm:ss:mmm (n,n) -` for the selection, and jump to a pasted one | queue | Not found anywhere (grep timestamp copy/link); proposed K task, scratch list (not in repo) |
| SRC-2026-12-05-1 T30 | Smooth sliderslide/sliderwhistle fade by alternating two custom indices per volume step | queue | Not in docs/plans/2026-12-04-p3-05-volume-automation.md (grep slide/alternat); proposed plan idea, scratch list (not in repo) |
| SRC-2026-12-05-1 T31 | Upload size budget is length-scaled (5 MB + 10 MB per minute), not a flat 10 MB | ask | docs/wiki/Drums-Stems-and-Keysounds.md:18 and crates/dawsu-application/src/bounce_plan.rs:12 call 10 MB "osu!'s ranking ceiling"; polish-manifesto-and-roadmap.md:303 calls it a conservative target; scratch list (not in repo) |
| SRC-2026-12-05-1 T32 | Allow choosing an addition bank before an addition exists (lazer #36705) | reject | Does not apply: dawsu lanes are concrete sounds (set + addition per lane), so there is no empty-bank state |
| SRC-2026-12-05-1 T33 | Preview lazer's quieter music bus vs stable's mix balance | reject | Player-side client mix; dawsu cannot know the player's settings and previews the map's own volumes |
| SRC-2026-12-05-1 T34 | Mode-aware preview for catch (no sliderslide/whistle) and taiko (don/kat from flags) | reject | dawsu edits osu!standard only (docs/wiki/FAQ.md:29); revisit if other modes are added |
| SRC-2026-12-05-1 T35 | osu!mania keysound pipeline: import mania hitsounds, storyboard overflow copier | exists | partial: mania import built (docs/wiki/FAQ.md:30); Magic Copy parity only listed in polish-manifesto-and-roadmap.md:445 |
| SRC-2026-12-05-A1 T1 | dawsu-foundation has zero third-party deps | exists | crates/dawsu-foundation/Cargo.toml:9-10; crates/dawsu-application/tests/architecture.rs:2 |
| SRC-2026-12-05-A1 T2 | dawsu-application stays a thin orchestrator (dep freeze) | exists | crates/dawsu-application/tests/architecture.rs:3 |
| SRC-2026-12-05-A1 T3 | 800 non-test LOC cap + legacy ratchet (+25) | exists | crates/dawsu-application/tests/architecture.rs:16,299 |
| SRC-2026-12-05-A1 T4 | Standalone test files <=1,200 LOC | queue | Q2: no check in any tests/architecture.rs |
| SRC-2026-12-05-A1 T5 | AGENTS.md:13 says ratchet lives in `tests/architecture.rs` (no root file) | easy-win | E1: real file crates/dawsu-application/tests/architecture.rs |
| SRC-2026-12-05-A1 T6 | pub(crate) view fields + bump view_revision | exists | crates/dawsu-application/src/lib.rs:784; tests/architecture.rs:5,289 |
| SRC-2026-12-05-A1 T7 | No thread::sleep / raw fs::write in the UI app | exists | apps/native/tests/architecture.rs:3 |
| SRC-2026-12-05-A1 T8 | safe_write for persisted data across the workspace | queue | Q2: module at crates/dawsu-foundation/src/lib.rs:13, but raw fs::write is banned only in apps/native |
| SRC-2026-12-05-A1 T9 | Pinned lazer oracle; fixtures checked; rerun when pin moves | exists | crates/dawsu-hitsounding/tests/oracle.rs; tools/lazer-oracle/README.md:27 |
| SRC-2026-12-05-A1 T10 | Sanitize NaN/Inf in DSP | exists | crates/dawsu-audio/src/lib.rs:546 |
| SRC-2026-12-05-A1 T11 | strip_unc_prefix before ShellExecuteW | exists | crates/dawsu-updater/src/install.rs:289,352 (folders.rs:131 opens URLs only) |
| SRC-2026-12-05-A1 T12 | Win32 handle-before-COM order; no &mut over SHM | reject | Not cheaply lintable; stays a review rule |
| SRC-2026-12-05-A1 T13 | Drop guards on in-flight flags | exists | crates/dawsu-application/tests/busy_guard.rs (4 lines lost in a1a8bc7, see K1) |
| SRC-2026-12-05-A1 T14 | No OnceLock<Result<..>> | exists | crates/dawsu-application/tests/architecture.rs:223 |
| SRC-2026-12-05-A1 T15 | Never trust DirEntry::metadata() on NTFS | queue | Q2: rule only, no check |
| SRC-2026-12-05-A1 T16 | One-command gate verify-handoff | exists | tools/verify-handoff.mjs:4-14 |
| SRC-2026-12-05-A1 T17 | AGENTS.md:27 smoke path `apps/native/src/smoke_tests.rs` (now a folder) | easy-win | E2: apps/native/src/smoke_tests/mod.rs |
| SRC-2026-12-05-A1 T18 | Merge gate: independent READY review | exists (unverified) | queue.config.json:203 sets reviewers for merges; the PR READY comment itself is not machine-checked |
| SRC-2026-12-05-A1 T19 | Opt-in pre-commit hook (whitespace, >5 MB) | exists | tools/git-hooks/pre-commit:9-24 |
| SRC-2026-12-05-A1 T20 | Paste manual native check + commit SHA in PR | easy-win | E12: no .github/pull_request_template.md, so nothing prompts it |
| SRC-2026-12-05-A1 T21 | Read docs/research before UI labels | exists | docs/research/ (4 files) |
| SRC-2026-12-05-A2 T1 | Drum detection / Node graph gone from menus | exists | apps/native/src/smoke_tests/palette_menus_prefs_modes.rs:471 |
| SRC-2026-12-05-A2 T2 | Old projects with detection lanes still open | exists | crates/dawsu-application/src/project.rs:815 |
| SRC-2026-12-05-A2 T3 | Pattern stamp / Rhythm Gallery removed | exists | smoke_tests/wave2_layout.rs:640; palette_menus_prefs_modes.rs:488 |
| SRC-2026-12-05-A2 T4 | Test fixture still names "Drum hit detection…" (zero-remnant) | queue | Q6: apps/native/src/palette.rs:414 (#[cfg(test)]) |
| SRC-2026-12-05-A3 T1 | Feature-gate check `--no-default-features` | queue | Q1: not in verify-handoff or CI; and it cannot drop bundle-osu-defaults for dawsu-native (cargo tree) |
| SRC-2026-12-05-A3 T2 | Strip `\\?\` before showing paths | exists | crates/dawsu-foundation/src/path.rs:8 display_path (tests apps/native/src/prompts.rs:393); local copies folders.rs:79, practice.rs:66 (Q2) |
| SRC-2026-12-05-A3 T3 | GPU smoke tests serialized | exists | .config/nextest.toml:1-13 |
| SRC-2026-12-05-A3 T4 | Override refs to CLAUDE.queue.md lines 64/18/29 | exists | CLAUDE.queue.md:18,29,64 match |
| SRC-2026-12-05-A4 T1 | Agents only add; push/merge for orchestrator | exists | ravenseat push-guard hook (blocked `ravenseat batch` in this run); queue.config.json |
| SRC-2026-12-05-A4 T2 | Queue docs present | exists | docs/queue/queue.md, plan-register.md, orchestration.md, board.md, mission-template.md |
| SRC-2026-12-05-A5 T1 | One slice per session with progress file + auditor | exists | roadmap-tasks.json; claude-progress.txt; tools/run-roadmap.ps1; .claude/agents/spec-auditor.md |
| SRC-2026-12-05-A5 T2 | No allocations on audio callbacks | exists | crates/dawsu-audio/tests/rt_no_alloc.rs |
| SRC-2026-12-05-A5 T3 | Exclusive single-diff audition | exists | crates/dawsu-audio/tests/exclusive_schedule.rs (PL-P3-04 partial 3/6) |
| SRC-2026-12-05-A5 T4 | RC sample checks: >=25 ms, <=5 ms impact, 44-byte blank | exists | crates/dawsu-application/src/sample_checks.rs:14,51,60 |
| SRC-2026-12-05-A5 T5 | RC: no MP3 hitsounds, <=48 kHz, zero unused files | dup | PL-P5-01 (sample_checks.rs:243 audits .mp3 but does not flag it) |
| SRC-2026-12-05-A5 T6 | `--no-default-features` builds pass at every phase gate | queue | Q1 |
| SRC-2026-12-05-A5 T7 | 4-part pre-write read-back check | exists | apps/native/src/export/verify_text.rs:17; PL-P5-02 |
| SRC-2026-12-05-A5 T8 | Zero stacked timing points; keep 5% SV mutes | dup | PL-P5-02 (not verified here) |
| SRC-2026-12-05-A6 T1 | README.md is one line; 60 lines lost in snapshot a1a8bc7 | ask | K1 |
| SRC-2026-12-05-A7 T1 | "--no-default-features omits CC BY-NC assets" (lines 3, 147) | queue | Q1: false for dawsu-native: dawsu-native -> dawsu-application "default" -> bundle-osu-defaults |
| SRC-2026-12-05-A7 T2 | reqwest listed "for update checks" | easy-win | E5: updater calls curl.exe (crates/dawsu-updater/src/transport.rs:31); reqwest only in crates/dawsu-stems/Cargo.toml:10 |
| SRC-2026-12-05-A7 T3 | `windows` 0.62.2 crate not listed | easy-win | E6: crates/dawsu-audio/Cargo.toml:18 |
| SRC-2026-12-05-A7 T4 | Ported-file and VST3 host notices | exists | crates/dawsu-hitsounding/src/lazer/; native/vst3-host/host.cpp |
| SRC-2026-12-05-A8 T1 | UI allowed/banned crate list | exists | apps/native/tests/architecture.rs:18-44 |
| SRC-2026-12-05-A8 T2 | Bans `dawsu-graph*` and `nodal` (crates removed) | easy-win | E3 |
| SRC-2026-12-05-A8 T3 | `src/smoke_tests.rs` path stale | easy-win | E4 |
| SRC-2026-12-05-A8 T4 | Non-blocking update() | dup | R-UX-UITHREAD-2, but it waits on the cancelled R-UX-GATE-UITHREAD and cannot start (sleep ban only: apps/native/tests/architecture.rs:3) |
| SRC-2026-12-05-A9 T1 | 21 CC BY-NC files behind bundle-osu-defaults | exists | crates/dawsu-application/Cargo.toml:8-9 |
| SRC-2026-12-05-A9 T2 | `--no-default-features` excludes these files | queue | Q1 (same leak) |
| SRC-2026-12-05-A10 T1 | DESIGN.md says Svelte 5 / Tauri | dup | STUDIO-DESIGN-1 |
| SRC-2026-12-05-A10 T2 | Start 1440x900, min 1024x720 | dup | Scope add to STUDIO-DESIGN-1: code starts 1600x900 (apps/native/src/lib.rs:115), sets no min size |
| SRC-2026-12-05-A11 T1 | DEVELOPMENT.md is the Tauri/npm build | dup | STUDIO-DEVDOC-1 |
| SRC-2026-12-05-A11 T2 | Names missing tools (everyday-check, ui-screenshot, perf-measure, apps/tauri) | dup | STUDIO-DEVDOC-1 acceptance 2 |
| SRC-2026-12-05-A11 T3 | "windows-checks.yml disabled"; workflow runs only clippy + test | ask | K2 (+ Q1 adds steps) |
| SRC-2026-12-05-A12 T1 | docs/FAQ.md redirects to wiki | exists | docs/FAQ.md:3 -> docs/wiki/FAQ.md |
| SRC-2026-12-05-A13 T1 | FEATURE-COVERAGE is the Tauri v1.1 ledger | dup | STUDIO-PRODUCT-1, PL-FEATURE-COVERAGE-1 |
| SRC-2026-12-05-A13 T2 | F042 Map preview "Not delivered" | dup | Scope add STUDIO-PRODUCT-1: exists apps/native/src/lib.rs:1379 |
| SRC-2026-12-05-A13 T3 | F087 `.dawsuks` "Not delivered" | dup | Scope add: crates/dawsu-application/src/keysound_session.rs:149 |
| SRC-2026-12-05-A13 T4 | F059 "Ten built-in drum maps" | dup | Scope add: 11 files in crates/dawsu-hitsounding/drum-map-presets/ |
| SRC-2026-12-05-A13 T5 | Release gates require "Graph" and "detection on the drum stem" | dup | Scope add (guardrail 2 conflict) |
| SRC-2026-12-05-A13 T6 | F083 cites QuickStartModal.svelte | dup | Scope add: apps/native/src/quick_start.rs |
| SRC-2026-12-05-A14 T1 | docs/FIRST-PROJECT.md redirects to wiki | exists | docs/FIRST-PROJECT.md:3 |
| SRC-2026-12-05-A15 T1 | PRODUCT.md: Tauri stack, "13-crate", E:/Obsidian path | dup | STUDIO-PRODUCT-1 (real: 15 crates + 2 apps, Cargo.toml:3-21) |
| SRC-2026-12-05-A16 T1 | Coverage as a gate | reject | Doc says one-time snapshot, not a gate |
| SRC-2026-12-05-A16 T2 | Updater transport 29% / download 53% "real gap" | queue | Q3 |
| SRC-2026-12-05-A16 T3 | Lowest UI files (sound_sets 5%, shared_base 15%, bounce 16%) | queue | Q4 (plan idea) |
| SRC-2026-12-05-A16 T4 | E:/dawsu-build machine paths | reject | Historic measurement record |
| SRC-2026-12-05-A17 T1 | 11 built-in drum map presets | exists | crates/dawsu-hitsounding/drum-map-presets/ (11 .dawsudrum) |
| SRC-2026-12-05-A17 T2 | Stem is a listening aid only | exists | palette_menus_prefs_modes.rs:471; CLAUDE.md:18 |
| SRC-2026-12-05-A17 T3 | Drum Map Editor "MIDI Learn" | queue | Q5: no "Learn" string in apps/native/src |
| SRC-2026-12-05-A17 T4 | "Humanise" label vs US-spelling rule | queue | Q6: apps/native/src/roll.rs:834; .claude/rules/egui-ui.md |
| SRC-2026-12-05-A17 T5 | Bounce: Smart 3-Tier, Auto-trim, Uniform kit peak | exists | apps/native/src/bounce.rs:219-228 |
| SRC-2026-12-05-A17 T6 | Typing Alt+K, Export MIDI, .dawsuks | exists | ribbon.rs:279; menus_data.rs:28; keysound_session.rs:149 |
| SRC-2026-12-05-A17 T7 | Remove downloaded model | exists | apps/native/src/stems.rs:238 |
| SRC-2026-12-05-A18 T1 | Revert mapset / Undo revert | exists | apps/native/src/menus_data.rs:25-26 |
| SRC-2026-12-05-A18 T2 | Locate… a moved mapset | exists | apps/native/src/start.rs:1429; crates/dawsu-application/src/base_layer.rs:1301 |
| SRC-2026-12-05-A18 T3 | Command palette | exists | apps/native/src/menus.rs:345 (Ctrl+K binding not checked) |
| SRC-2026-12-05-A18 T4 | Read-back failure blocks export | exists | apps/native/src/export/verify_text.rs:17 |
| SRC-2026-12-05-A19 T1 | Map preview + own window | exists | apps/native/src/lib.rs:1379; workspace_zones.rs:210 |
| SRC-2026-12-05-A19 T2 | Pads | exists | apps/native/src/status.rs:139 |
| SRC-2026-12-05-A19 T3 | "Lane colour…" vs UI "Lane color…" | easy-win | E10: apps/native/src/lane_menu.rs:31 |
| SRC-2026-12-05-A19 T4 | Used lanes only / Collapse sample layers | exists | apps/native/src/menus_data.rs:112-113 |
| SRC-2026-12-05-A19 T5 | Tauri-era screenshots | dup | STUDIO-SHOTS-1 |
| SRC-2026-12-05-A20 T1 | crash.log rotates at 512 KiB | exists | apps/native/src/crash.rs:18 |
| SRC-2026-12-05-A20 T2 | Help > Report a bug / Open crash log folder | exists | apps/native/src/menus_data.rs:133,135 |
| SRC-2026-12-05-A20 T3 | Bug / feature issue forms | exists | .github/ISSUE_TEMPLATE/bug_report.yml, feature_request.yml |
| SRC-2026-12-05-A21 T1 | Requires WebView2 runtime | easy-win | E7: no WebView2 in installer/, workflows or apps/native/src |
| SRC-2026-12-05-A21 T2 | "Audio pill" (banned UI jargon) | easy-win | E8: .claude/rules/egui-ui.md |
| SRC-2026-12-05-A21 T3 | "Preferences → Colours" vs UI "Colors" | easy-win | E9: apps/native/src/prefs.rs:40 |
| SRC-2026-12-05-A21 T4 | Interface scale 90-200% | exists | apps/native/src/prefs.rs:20-32 |
| SRC-2026-12-05-A21 T5 | Bundled default sounds fill gaps | exists | crates/dawsu-application/src/default_sounds.rs |
| SRC-2026-12-05-A21 T6 | Reload / Keep my edits on external change | exists | apps/native/src/status.rs:180 |
| SRC-2026-12-05-A22 T1 | Shared Base labels and tabs drifted | easy-win | E11: apps/native/src/shared_base.rs:141-364 |
| SRC-2026-12-05-A22 T2 | "Match leniency (ms)" label in Shared Base | easy-win | E11: control exists but is labelled "Match within (ms)", 0-50 ms (hs_labels.rs:5; shared_base.rs:10,199) |
| SRC-2026-12-05-A22 T3 | Export: Unused files dry-run, 32-bit float | exists | apps/native/src/export.rs:197,688 |
| SRC-2026-12-05-A22 T4 | Mute unmatched slider ends | exists | apps/native/src/hs_labels.rs:13 |
| SRC-2026-12-05-B1 T1 | Remove Pattern Stamp (code, menu, Rhythm Gallery) | exists | apps/native/src/smoke_tests/palette_menus_prefs_modes.rs (`menus_have_no_pattern_stamp`); smoke_tests/wave2_layout.rs:640 |
| SRC-2026-12-05-B1 T2 | Side Panel closed on first launch; Batch Volume only with selection or range | exists | crates/dawsu-application/src/preferences.rs (`default_preferences_start_with_side_panel_closed`); smoke_tests/timeline_inspector_edit.rs (`batch_volume_shows_only_with_selection…`) |
| SRC-2026-12-05-B1 T3 | Cubase corner zoom sliders; status-bar and ruler-row zoom removed | exists | apps/native/src/smoke_tests/zoom_sliders.rs:99 |
| SRC-2026-12-05-B1 T4 | Media table Name/Folder/Length, Folder sort | exists | crates/dawsu-media-pool/src/query.rs:382,429 |
| SRC-2026-12-05-B1 T5 | Drum Map plain headers + "Show MIDI columns" | exists | apps/native/src/drum_setup_table.rs (`show_midi_columns`); smoke_tests/drum_map_setup.rs (`drum_map_midi_columns_toggle`) |
| SRC-2026-12-05-B1 T6 | Menus fold into one button; transport centred | exists | apps/native/src/smoke_tests/fix09_transport_center.rs; apps/native/src/top_bar.rs:31 |
| SRC-2026-12-05-B1 T7 | Remember "Show MIDI columns" across sessions (assumption 6) | reject | Plan says add only if wanted; no request |
| SRC-2026-12-05-B1 T8 | Bottom mode tabs + Playhead Behavior Cluster (pushed to Phase 4, "own /plan-doc") | queue | No plan entry or P4 ledger task names them (PL-P4-01..04 titles, roadmap-tasks.json P4-*); harness plan:517-526 |
| SRC-2026-12-05-B1 T9 | Status line has no "built" marker | easy-win | docs/plans/2026-12-03-p2-02-workspace-declutter.md:3; ledger P2-02 passes:true |
| SRC-2026-12-05-B2 T1 | Autonomous `claude -p` runner harness (tools/roadmap/*) | reject | Dropped as PL-HARNESS (plan register, drop); replaced by Ravenseat (CLAUDE.queue.md); tools/roadmap absent |
| SRC-2026-12-05-B2 T2 | Phase R: remove Drum Detection + Node Graph, old projects still load | exists | smoke_tests/palette_menus_prefs_modes.rs (`menus_have_no_detection_or_graph_items`); crates/dawsu-application/src/project.rs:819-825 |
| SRC-2026-12-05-B2 T3 | Phase 1 FIX-01/02/03/04/08/09/10, path strip, wording, 0-matched reason | exists | roadmap-tasks.json P1-01..P2-01b passes:true; commits d8566bf (#209), 5215814 (#211); drum_vst.rs:390-392; vst3.rs:458,761; smoke_tests/mod.rs:73; fix04_follow_and_snap.rs; export/review.rs:148 |
| SRC-2026-12-05-B2 T4 | P1-05 Invert Horizontal Scroll preference (+ round-trip test) | ask | No `invert` in preferences.rs or prefs.rs; middle-drag part exists (smoke_tests/fix05_scroll_zoom.rs:3) |
| SRC-2026-12-05-B2 T5 | P1-08 MP3 first-audible-frame parity with lazer (BASS OLDGAPS=1) | ask | crates/dawsu-audio/src/decode.rs:108 still `gapless(true)`; no MP3 fixture or `--audio` oracle JSON; ledger P1-02 says passes:true |
| SRC-2026-12-05-B2 T6 | P1-14 Mixer master strip fits a 200 px panel | ask | No test; apps/native/src/mixer.rs:684 still a pinned 180 px card; may be fixed under another name |
| SRC-2026-12-05-B2 T7 | Phase exits: tag v1.6.0-alpha.2 / alpha.3 after Phases 1 and 2 | ask | Phases 1-2 closed (roadmap-tasks.json), but newest tag/release is v1.6.0-alpha.1; Cargo.toml:25 `1.6.0-alpha.1` |
| SRC-2026-12-05-B2 T8 | Co-occurrence packer "dropped: already exists (index_packing.rs)" | ask | Conflicts with roadmap-tasks.json P4-02 passes:false, PL-P4-02 idea and v2-scope.md:20 "in scope"; crates/dawsu-hitsounding/src/index_packing.rs:1-6 |
| SRC-2026-12-05-B2 T9 | Phase 3 items: v128→v14 test, lazer "Edit externally", RC sample checks | exists | crates/dawsu-osu-format/tests/format.rs:36-87; apps/native/src/osu_link_ui.rs:96; crates/dawsu-application/src/sample_checks.rs:51; rest in PL-P5-01 |
| SRC-2026-12-05-B2 T10 | Phase 5: Mixer audit, keysound overlap/polyphony ops | exists | PL-P4-04 (overlap/polyphony tools), PL-P5-0x |
| SRC-2026-12-05-B2 T11 | Status line "draft, awaiting approval" | easy-win | docs/plans/2026-12-03-roadmap-v2-autonomous-harness.md:3 |
| SRC-2026-12-05-B3 T1 | Preset store + import split (S1) | exists | crates/dawsu-application/src/drum_sample_presets.rs; queue R-I129-S1 done |
| SRC-2026-12-05-B3 T2 | Apply on worker, one undo (S2) | exists | crates/dawsu-application/src/drum_preset_jobs.rs; R-I129-S2 done |
| SRC-2026-12-05-B3 T3 | Save samples as preset + Setup UI (S3/S4) | exists | apps/native/src/drum_setup_presets.rs; R-I129-S3S4 done |
| SRC-2026-12-05-B3 T4 | Export with preset samples (S5, FU1/FU2) | exists | apps/native/src/drum_setup_presets.rs:123-136; R-FIX-DRUMROWS 16f1510 (FU1 UI hunk deliberately not re-applied, commit body) |
| SRC-2026-12-05-B3 T5 | Comment/close issue #129 after merge (Part A + all parts) | ask | gh issue 129 is OPEN with one comment ("Part 1 merged in #246"); S2-S5 + FU merged since |
| SRC-2026-12-05-B3 T6 | Per-sample editor, disk-use cap | reject | Plan non-goal: add when users ask |
| SRC-2026-12-05-B3 T7 | Status line "Waiting for owner approval" | easy-win | docs/plans/2026-12-04-i129-drum-map-samples-and-presets.md:3 |
| SRC-2026-12-05-B4 T1 | One boundary rule for cycle + reversed skip range (S1) | exists | crates/dawsu-audio/src/cycle.rs |
| SRC-2026-12-05-B4 T2 | Cycle band gesture, colours, hints (S2) | exists | apps/native/src/cycle_ruler.rs; apps/native/src/smoke_tests/cycle_ruler.rs |
| SRC-2026-12-05-B4 T3 | CC123 + CC64 flush on wrap | exists | crates/dawsu-application/src/drum_vst.rs:500-536 |
| SRC-2026-12-05-B4 T4 | Lower-band vertical drag zoom (S3) | exists | apps/native/src/smoke_tests/ruler_zoom.rs |
| SRC-2026-12-05-B4 T5 | Drum-VST hits in [L, L+latency) silent after wrap/skip ("own follow-up if audible") | queue | Risk table line 314; `reset` clears `last_block_end_ms` (drum_vst.rs:323-336,366); no finding, plan or task |
| SRC-2026-12-05-B4 T6 | Move whole region, pan during zoom drag, declick fade | reject | Owner non-goals / decision 6.8; add on request |
| SRC-2026-12-05-B4 T7 | Broken spec link to docs/MASTER_ROADMAP.md | easy-win | p2-03:8; file dropped in a334afe |
| SRC-2026-12-05-B4 T8 | Plan register PL-P2-03 says `idea` although built | ask | roadmap-tasks.json P2-03 passes:true; orchestrator-only register edit |
| SRC-2026-12-05-B5 T1 | Lane selection API + header clicks (S1) | exists | crates/dawsu-application/src/lane_selection.rs; apps/native/src/smoke_tests/lane_select.rs |
| SRC-2026-12-05-B5 T2 | Bulk Mute/Solo/Colour/Remove (S2) | exists | crates/dawsu-application/src/lane_bulk.rs |
| SRC-2026-12-05-B5 T3 | Inspector Enter shifts / Ctrl+Enter sets (S3) | exists | apps/native/src/inspector_entry.rs; smoke_tests/inspector_entry.rs |
| SRC-2026-12-05-B5 T4 | Folder drag reorder, never across folders (S5) | exists | apps/native/src/folder_dnd.rs:1-4,55 |
| SRC-2026-12-05-B5 T5 | Drop grouping, flac/mp3→wav, polling library watcher (S6) | exists | crates/dawsu-application/src/tests/lane_drop.rs:58; crates/dawsu-media-pool/src/watch.rs:1-12 |
| SRC-2026-12-05-B5 T6 | Re-check mp3 ban against live RC | reject | RC still requires hitsounds as wav/ogg; assumption holds |
| SRC-2026-12-05-B5 T7 | Broken spec links to MASTER_ROADMAP.md | easy-win | p2-04:8 (also :310, :319, :320 text refs) |
| SRC-2026-12-05-B5 T8 | Plan register PL-P2-04 says `idea` although built | ask | roadmap-tasks.json P2-04 passes:true; orchestrator-only |
| SRC-2026-12-05-B6 T1 | Hit painter mesh, same-column collapse, culling | exists | apps/native/src/hit_paint.rs; apps/native/src/song_cull.rs |
| SRC-2026-12-05-B6 T2 | Ignored paint benchmark, not gated | exists | apps/native/src/smoke_tests/perf_timeline.rs |
| SRC-2026-12-05-B6 T3 | GPU memory cut + failure dialog naming WGPU_BACKEND=gl | exists | apps/native/src/gpu_memory.rs:12,70,91 |
| SRC-2026-12-05-B6 T4 | Phase 2 gate + catch-all review | exists | queue R-P2-05-S7 done |
| SRC-2026-12-05-B6 T5 | App-level text cache only if profiling shows need | reject | Non-goal [R-M1]; epaint caches galleys |
| SRC-2026-12-05-B6 T6 | Broken spec link to MASTER_ROADMAP.md | easy-win | p2-05:9 |
| SRC-2026-12-05-B7 T1 | Per-moment MomentOutcome | exists | crates/dawsu-hitsounding/src/copy/matching.rs:45 |
| SRC-2026-12-05-B7 T2 | Honest verdict, warn never block | exists | apps/native/src/export/review.rs:148-151 |
| SRC-2026-12-05-B7 T3 | Review list, unmatched first, click to seek | exists | apps/native/src/export/review_list.rs:20 |
| SRC-2026-12-05-B7 T4 | Shared labels only for truly shared options | exists | apps/native/src/hs_labels.rs:1-35 |
| SRC-2026-12-05-B7 T5 | F8 / Shift+F8 step output problems | exists | queue R-P3-01-S5 done |
| SRC-2026-12-05-B7 T6 | "Missing sample" / "suppressed by override" outcomes, mixed set/index conflict check (A1, non-goals → RC-01) | queue | RC-01 = PL-P5-01; its entry does not name them; no code (grep MissingSample/suppressed empty) |
| SRC-2026-12-05-B7 T7 | Review list in the Copy dialog too (A2) | reject | Owner never asked; P3-02c makes the Overview the second Export screen |
| SRC-2026-12-05-B7 T8 | Dense mapsets with 15+ targets not measured | queue | Merged into the perf-measurement item (B8 T6) |
| SRC-2026-12-05-B8 T1 | Overview domain + job (S1a/S1b, merged 58b3f35/990cea7) | exists | Wiring dropped by a1a8bc7; carried by OVX-0 (docs/plans/2026-12-05-p3-02c-overview-export.md §7.1 C1, Q0) |
| SRC-2026-12-05-B8 T2 | In-editor panel + textures (S2) | exists | Replaced by Overview screen; R-P3-02b-SCR-1a2 removes it |
| SRC-2026-12-05-B8 T3 | S3 panel clicks | exists | Cancelled, superseded by SCR-1a (p3-02b §4.2) |
| SRC-2026-12-05-B8 T4 | S2b stars in app, remembered on/off, View row in MENUS (PL-FINDING-16/17) | ask | Queue says done; not on main (preferences.rs has no `show_mapset_overview`). Track brings preferences.rs, start.rs, menus.rs back via OVX-0, but S1a's `stars_for` in crates/dawsu-songs/src/songs_index.rs (+91) and the watch flag in osu_watch.rs (+35) stay lost under Q0 |
| SRC-2026-12-05-B8 T5 | BPM/meter labels on the Song row | queue | Deferred P3-02 §8.2.7 → P3-03 OD6 → P3-04 sections, which lists it as non-goal (p3-04:30); orphaned |
| SRC-2026-12-05-B8 T6 | Measure decompile time / quad cost on large mapsets ("S3 manual F12 check") | queue | S3 cancelled, so the measurement has no home; related PL-FINDING-15 (integrity 2.5 s per pair) |
| SRC-2026-12-05-B8 T7 | `TextureHandle::set_partial` updates | reject | Only if a measurement shows need |
| SRC-2026-12-05-B8 T8 | Status "No code changes yet" | easy-win | docs/plans/2026-12-04-p3-02-mapset-overview.md:3 |
| SRC-2026-12-05-B9 T1 | Overview screen shell (SCR-1a) | exists | queue R-P3-02b-SCR-1a (review) |
| SRC-2026-12-05-B9 T2 | Panel removal + ruler/zoom/info strip (SCR-1a2, SCR-1b) | exists | queue R-P3-02b-SCR-1a2, R-P3-02b-SCR-1b waiting |
| SRC-2026-12-05-B9 T3 | Import from HS button (SCR-2) | exists | In plan §4.1, waits on P3-03 S4; queue it when S4 is queued |
| SRC-2026-12-05-B9 T4 | Vol presets; "open straight into editor" preference | reject | Non-goals: add when owner asks |
| SRC-2026-12-05-B9 T5 | Status "draft for /plan-review … No code changes yet" | easy-win | docs/plans/2026-12-04-p3-02b-overview-screen.md:3 (Revision 1 in §8; SCR-1a in review) |
| SRC-2026-12-05-B10 T1 | S1 integrity dry-run core (merged a44f3d3) | ask | `pub mod integrity;` removed by a1a8bc7 (crates/dawsu-hitsounding/src/lib.rs); integrity.rs + mixes.rs C1 test now dead; base e0b64ac had it, so OVX-0 merge keeps it removed under Q0; R-P3-03-S2 and R-RV-PACK1 build on it |
| SRC-2026-12-05-B10 T2 | S2 uncovered moments + clean rule | exists | queue R-P3-03-S2 waiting |
| SRC-2026-12-05-B10 T3 | S3-S7 (master pick, closed master, layered moments, badges, Import) | exists | In plan §8.3; register PL-P3-03 shows "partial 1/2"; queue after S2 |
| SRC-2026-12-05-B10 T4 | OD6 deferrals: Apply Global Blend → P3-05; timing/kiai/bookmark consistency → RC-01; Difficulty-menu Import entry | queue | P3-05 plan never mentions Global Blend (grep); PL-P5-01 does not name the consistency checks |
| SRC-2026-12-05-B10 T5 | OD7: Copy refuses a difficulty it cannot mix; badge says why | exists | Decision A in plan §6; built in S3+/S6 |
| SRC-2026-12-05-B10 T6 | Check cost 2.5 s per pair on catalyst | dup | PL-FINDING-15 |
| SRC-2026-12-05-B10 T7 | Status "No code changes yet" | easy-win | docs/plans/2026-12-04-p3-03-cross-diff-integrity.md:3 |
| SRC-2026-12-05-B11 T1 | S1 exclusivity regression tests | exists | crates/dawsu-audio/tests/exclusive_schedule.rs |
| SRC-2026-12-05-B11 T2 | S2 cue builder extraction (merged 3169678) | ask | a1a8bc7 removed `mod cue_schedule;`, re-inlined the builder (app_playback.rs:762-830) and raised the ratchet 763→835 (crates/dawsu-application/tests/architecture.rs); cue_schedule.rs is dead; OVX-0 keeps it so under Q0; R-P3-04-S3a/S3b depend on S2 |
| SRC-2026-12-05-B11 T3 | S4 sections + guarded cycle (merged c1df542) | exists | crates/dawsu-application/src/mapset_overview/sections.rs; comes back with OVX-0's `pub mod mapset_overview;` |
| SRC-2026-12-05-B11 T4 | S6 Link and Pin | exists | Cancelled (p3-02b §4.3, SD5) |
| SRC-2026-12-05-B11 T5 | Limiter envelope not reset on `Command::Load` (left to cancelled S6 step 3) | dup | R-RV-PACK1 remark: R-P3-04-S1 review L2 (exclusive_schedule.rs:8); crates/dawsu-audio/src/lib.rs:2421-2428 |
| SRC-2026-12-05-B11 T9 | FX-tail-across-reload check (R4) left to cancelled S6 step 3 | queue | Plan §8.5; no test, no checklist line in R-P3-04-S5 |
| SRC-2026-12-05-B11 T6 | R16: Export preview replaced by edits (MJ1) | exists | queue R-P3-04-S3b "Export preview guard" |
| SRC-2026-12-05-B11 T7 | R16: Export preview sends no VST schedule (MJ4) | queue | Plan says out of scope; no task, finding or plan entry |
| SRC-2026-12-05-B11 T8 | Status "No code changes yet" | easy-win | docs/plans/2026-12-04-p3-04-audition-sections.md:3 |
| SRC-2026-12-05-B12 T1 | S0 Level floor, `level_at`, green-line helper extraction, legacy probe | ask | Queue done, not on main: no `fn level_at`, no `mod green_line_text`, no `volume_curve_probe` test; compile.rs unslimmed. Track has them (diff e0b64ac..track: volume_envelope +51, compile.rs, lib.rs +3), so OVX-0 likely restores them; verify |
| SRC-2026-12-05-B12 T2 | S1a rasterizer + S3 group math | ask | volume_raster.rs/volume_group.rs on main but undeclared in lib.rs and call missing `level_at` (volume_raster.rs:144, volume_group.rs:197); never merged to main (0daebb5 not an ancestor); arrive via OVX-0 |
| SRC-2026-12-05-B12 T3 | S1b, S2, S4-S7 | exists | queue R-P3-05-S1b..S7 waiting |
| SRC-2026-12-05-B12 T4 | OD9 follow-up: legacy Shared Base Volume tab / Export "Apply volume envelope" compounds every Export (probe: 50→25, own volume wins) | queue | Plan §8.6 confirms the bug; S5b fixes only curve targets; no task, finding or plan entry |
| SRC-2026-12-05-B12 T5 | Curve in the editor timeline Volume drawer | queue | Non-goal "proposed for a later slice" (p3-05:27); no entry |
| SRC-2026-12-05-B12 T6 | Bezier and other curve shapes | reject | OD6 deferred by owner; add on request |
| SRC-2026-12-05-B12 T7 | Coarser volume step if mappers see "barcodes" | reject | Conditional on user reports (R4) |
| SRC-2026-12-05-B12 T8 | Group as bindable command if no room in commands.rs | exists | R-P3-05-S7 step 0 (plan §8.3) |
| SRC-2026-12-05-B12 T9 | Status "No code changes yet" | easy-win | docs/plans/2026-12-04-p3-05-volume-automation.md:3 |
| SRC-2026-12-05-B13 T1 | Name the release v2.0.0 (updater ordering) | exists | crates/dawsu-updater/src/release.rs `is_newer_version` |
| SRC-2026-12-05-B13 T2 | macOS/Linux port "not yet in the roadmap" | easy-win | Now PL-PORT-MACLINUX; v2-scope.md:23 stale |
| SRC-2026-12-05-B13 T3 | All 9 UX review jobs in 2.0 scope | ask | 6 of them (R-UX-BOUNCE, -UITHREAD-2, -DRUMS, -START, -TIMELINE, -COPY-POLISH) wait on cancelled gates R-UX-GATE-A11Y/-UITHREAD (queue show) and never start |
| SRC-2026-12-05-B13 T4 | P4-02 sample packer in scope | dup | SRC-2026-12-05-B2 T8 |
| SRC-2026-12-05-B13 T5 | Windows-only checks; full macOS/Linux pass before release | exists | PL-PORT-MACLINUX |
| SRC-2026-12-05-B14 T1 | OVX-0: merge track, restore overview wiring only (Q0), test-name ledger | exists | Plan §7 (owner: "Write plan only", not queued) |
| SRC-2026-12-05-B14 T2 | OVX-1/2a/2b: Overview as second Export screen | exists | Plan §7.4 |
| SRC-2026-12-05-B14 T3 | Q0 scope gap: snapshot also dropped P3-03 S1, P3-04 S2 and S2b parts that queued work depends on | ask | See B10 T1, B11 T2, B8 T4; one consolidated owner question |
| SRC-2026-12-05-B14 T4 | m1: debug_drawer release fix lands before OVX-0 | exists | PR #252 (6de4a29 "fix/release-build-and-docs") |
| SRC-2026-12-05-B14 T5 | m4: mouse blocking under the Export modal unverified | exists | Test `rows_ignore_clicks_under_open_export_window` planned in OVX-2b |
| SRC-2026-12-05-B15 T1 | Long jobs off the UI thread, busy screen, close guard | exists | apps/native/src/closing.rs:1-14 |
| SRC-2026-12-05-B15 T2 | Window must not close during disk writes | exists | queue R-FINDINGS-2 (F11) |
| SRC-2026-12-05-B16 T1 | Channel order as priority | exists | crates/dawsu-application/src/mixes.rs:425 |
| SRC-2026-12-05-B16 T2 | Per-difficulty fallback sound / hitsound-only export | exists | apps/native/src/export.rs:45; apps/native/src/announce.rs:30 |
| SRC-2026-12-05-B16 T3 | Background update, install on close | exists | crates/dawsu-updater/src/lib.rs:1; apps/native/src/prefs.rs:475 |
| SRC-2026-12-05-B16 T4 | Skin override for preview | exists | crates/dawsu-application/src/preferences.rs:87-89 |
| SRC-2026-12-05-B17 T1 | Shared volume/velocity transform engine | exists | crates/dawsu-editor/src/volume_transform.rs |
| SRC-2026-12-05-B17 T2 | Smart-control handles UI | exists | apps/native/src/volume_handles.rs; smoke_tests/volume_handles.rs |
| SRC-2026-12-05-B17 T3 | §7 addendum: double-click-drag insert/wipe, Alt/Shift insert drags, Insert volume presets | exists | crates/dawsu-editor/src/tools.rs:510; paint.rs:7-8; apps/native/src/ribbon.rs:428 |
| SRC-2026-12-05-B18 T1 | VST3 scan allowlist (disable bundles before probing) | ask | Never built: no `disabled_vst3_paths` in code or history (only plan commit 9139fc5); archived while "waiting for user approval"; crash blacklist exists (crates/dawsu-audio-instruments/src/scanner.rs:41) |
| SRC-2026-12-05-B18 T2 | Archived status line implies built | easy-win | docs/plans/archive/2026-12-02-vst3-scan-disable-allowlist.md:3 |
| SRC-2026-12-05-C1 T1 | Drive playhead from the audio callback's sample counter; latency offsets only the drawn playhead | exists | crates/dawsu-audio/src/telemetry.rs:6; crates/dawsu-audio/AGENTS.md:7 |
| SRC-2026-12-05-C1 T2 | Match osu!/lazer MP3 decode start (priming) so red lines land at 0 ms | queue | tools/lazer-oracle/README.md:19-25 produces `--audio` figures, but no Rust test reads them (rg finds no consumer). See the scratch list (not in repo) |
| SRC-2026-12-05-C1 T3 | Binary-search culling and batched `egui::Mesh` for hits | exists | apps/native/src/timeline_paint.rs:1; apps/native/src/song_cull.rs:1; PL-P2-05 verified |
| SRC-2026-12-05-C1 T4 | Waveform LOD mip buckets | exists | apps/native/src/wave.rs:110-112 |
| SRC-2026-12-05-C1 T5 | Cache `Arc<Galley>` for ruler and lane labels | reject | P2-05 perf gate passed without it (PL-P2-05 verified); reopen only if a profile shows text layout hot |
| SRC-2026-12-05-C1 T6 | VST3 same-pitch Note-Off gap, CC123/CC64 flush on stop/seek/loop, instruments integration tests | exists | crates/dawsu-audio-instruments/tests/instruments_integration.rs:1-3; tests/architecture.rs:1 |
| SRC-2026-12-05-C1 T7 | Guard zero-width first-frame rect; rebuild lanes and repaint on mode switch | exists | apps/native/src/timeline.rs:835; apps/native/src/debug_drawer.rs:70 |
| SRC-2026-12-05-C1 T8 | Owner-parent VST3 editor windows; opt-in always-on-top | exists | native/vst3-host/host.cpp:302-303; apps/native/src/prefs.rs:576-578 |
| SRC-2026-12-05-C1 T9 | Master headroom and per-mode Inspector state (FIX-12) | dup (parallel list) | Limiter half already in code: crates/dawsu-audio/src/lib.rs:283-291; Inspector leak not checked |
| SRC-2026-12-05-C1 T10 | 3-state Follow (Off/Active/Suspended, amber) (FIX-04) | dup (parallel list) | Conflict: code has it: apps/native/src/follow_ui.rs:73-98, smoke_tests/fix04_follow_and_snap.rs, T-002 done |
| SRC-2026-12-05-C1 T11 | Viewport-proportional Shift+wheel pan, middle drag, zoom-out cap (FIX-05) | dup (parallel list) | Conflict: code has it: apps/native/src/timeline.rs:97 (`zoom_out_cap`), :972 (middle drag), smoke_tests/fix05_scroll_zoom.rs, T-003 done |
| SRC-2026-12-05-C1 T12 | One drumstick sprite cursor with tip hotspot | exists | apps/native/src/timeline_ux.rs:311-355; smoke_tests/fix06_drumstick_cursor.rs |
| SRC-2026-12-05-C1 T13 | Row-height-clamped diamonds, fast-roll compression | exists | apps/native/src/hit_paint.rs:117; apps/native/src/timeline_paint.rs:26 |
| SRC-2026-12-05-C1 T14 | Bookmark pins on ruler, guide lines, click to seek | exists | apps/native/src/bookmark_pins.rs:1; apps/native/src/timeline.rs:2175 |
| SRC-2026-12-05-C1 T15 | Transport centred regardless of title length | exists | apps/native/src/smoke_tests/fix09_transport_center.rs |
| SRC-2026-12-05-C1 T16 | Split ruler cycle band, sample-accurate loop wrap | exists | crates/dawsu-audio/src/cycle.rs:1; apps/native/src/cycle_ruler.rs. Plan register is stale: PL-P2-03 still says `idea` |
| SRC-2026-12-05-C1 T17 | Side panel closed by default, contextual Batch Volume, zoom folded | exists | docs/plans/2026-12-03-p2-02-workspace-declutter.md; apps/native/src/workspace_zones.rs; roadmap-tasks.json:125 |
| SRC-2026-12-05-C1 T18 | Mode buttons as protruding bottom tabs plus a Playhead Behavior cluster | ask | Deferred by the P2-02 plan (docs/plans/2026-12-03-p2-02-workspace-declutter.md:23,112) to an old "Phase 4" that has no plan entry, and not in v2 scope. See the scratch list (not in repo) |
| SRC-2026-12-05-C1 T19 | Spectrum analyzer off until asked | exists | rust/MAP.md:57 (batch 23: Spectrum button turns the tap on); apps/native/src/repaint.rs:21 |
| SRC-2026-12-05-C1 T20 | Deduplicate Recent mapsets | exists | crates/dawsu-application/src/preferences.rs:315,398 |
| SRC-2026-12-05-C1 T21 | One Folders tab; clarify global vs per-map Song offset | dup (parallel list) | apps/native/src/prefs.rs:548-558 vs :597-611; :502 vs :713 |
| SRC-2026-12-05-C1 T22 | Quick Start tour points at real panels | exists | queue R-UX-START ("tour text"). R-UX-START never starts: it waits on cancelled R-UX-GATE-A11Y. See A4 |
| SRC-2026-12-05-C1 T23 | Retake README/wiki screenshots | exists | queue STUDIO-SHOTS-1 |
| SRC-2026-12-05-C1 T24 | One multi-diff flow; per-moment match reason; no green verdict at 0 matched | exists | PL-P3-01 built; R-P3-01-S1, -S2, -S3 done |
| SRC-2026-12-05-C1 T25 | Keep 5% slider/spinner-end mutes through bulk edits | exists | crates/dawsu-hitsounding/src/volume_raster/tests.rs:210 |
| SRC-2026-12-05-C1 T26 | Compile volumes into fewest green lines, never two on one ms | exists | crates/dawsu-hitsounding/src/compile.rs:75; R-P3-05-S1a done; PL-P3-05 |
| SRC-2026-12-05-C1 T27 | Fold drum detection into Node Graph Simple Flow with an "unranked" notice (WF-02, invariant 6) | reject | Guardrail: Drum Detection and Node Graph are permanently removed (CLAUDE.md guardrail 2; rust/MAP.md:49-50). The doc text is stale (doc-fix D1) |
| SRC-2026-12-05-C1 T28 | Frame `+ Stem` as a listening aid only | exists | CLAUDE.md guardrail 2; crates/dawsu-stems/AGENTS.md:3,7 |
| SRC-2026-12-05-C1 T29 | Live RC checks: peak delay >5 ms, <25 ms samples, MP3 hitsounds, 44-byte blank, quiet objects, leftover [Hitsounds], .osz budget, taiko finisher snap, mania chord duplicates | exists | PL-P5-01 (sources this doc). The sub-checks are not listed in roadmap-tasks.json P5-01: add them as plan notes when P5-01 is shaped |
| SRC-2026-12-05-C1 T30 | "Verify with MV" button (POST localhost:5005/beatmap/runChecks) | exists | PL-P5-01; the same call exists in tools/mv-oracle/server.mjs:63 |
| SRC-2026-12-05-C1 T31 | F8 jumps to the next conflict | exists | R-P3-01-S5 done |
| SRC-2026-12-05-C1 T32 | Unused-sample dry run to Backup Trash, restore points, recovery outside the mapset | exists | crates/dawsu-application/src/tests/project_workflow_b.rs:710,1283; Revert to original (rust/MAP.md:57 batch 2); PL-P5-01 |
| SRC-2026-12-05-C1 T33 | Bump lazer-oracle pin; Soft/Drum green lines survive stable/lazer round trip; lazer temp edit folders | dup (parallel list) | LAZER-01; also PL-P5-02; lazer temp folder handled in crates/dawsu-application/src/osu_link.rs:7 |
| SRC-2026-12-05-C1 T34 | Multi-lane select and cross-lane edits | exists | apps/native/src/lane_select.rs; smoke_tests/lane_select.rs. Plan register is stale: PL-P2-04 still says `idea` |
| SRC-2026-12-05-C1 T35 | Velocity-tiered VST3 drum bounce with Ghost Notes lane | exists | PL-P4-01 |
| SRC-2026-12-05-C1 T36 | Single-index co-occurrence packer | exists | PL-P4-02; crates/dawsu-hitsounding/src/index_packing.rs |
| SRC-2026-12-05-C1 T37 | Drag-delay pointer FSM and Cubase `.drm` interop | exists | PL-P4-03 |
| SRC-2026-12-05-C1 T38 | Non-destructive quantize, plain-named polyphony tools, CC lanes | exists | PL-P4-04 |
| SRC-2026-12-05-C1 T39 | `.dawsuset` kits, key presets, live take recording | dup (parallel list) | PRO-01 |
| SRC-2026-12-05-C1 T40 | Mapset-as-Tracks Overview | exists | PL-P3-02, PL-P3-03, PL-P3-04, PL-P3-05 |
| SRC-2026-12-05-C1 T41 | Multi-out VST3 returns, FX sends, ASIO, Client Link, Pitch Vision | reject | Not in the owner's v2.0 scope (docs/plans/2026-12-04-v2-scope.md); revisit after 2.0 |
| SRC-2026-12-05-C1 T42 | macOS and Linux builds | exists | PL-PORT-MACLINUX |
| SRC-2026-12-05-C1 T43 | Split monolith files only when a task touches them | exists | AGENTS.md file-size cap; crates/dawsu-application/AGENTS.md:10; tests/architecture.rs ratchets |
| SRC-2026-12-05-C1 T44 | Gate runs `cargo check --workspace --no-default-features` and `node --test tools/verify-handoff.test.mjs tools/mv-oracle/oracle.test.mjs` | queue | Neither runs anywhere: tools/verify-handoff.mjs:6-16 lists clippy, test, build only; .github/workflows/windows-checks.yml:55,59 runs clippy and test only. The feature gate guards `bundle-osu-defaults` (CC BY-NC, crates/dawsu-application/Cargo.toml:8-9). See Q1 |
| SRC-2026-12-05-C1 T45 | Optimised dependencies in dev builds | exists | Cargo.toml:49-50 |
| SRC-2026-12-05-C1 T46 | `display_path` strips `\\?\` in UI strings | exists | crates/dawsu-foundation/src/path.rs:8 |
| SRC-2026-12-05-C1 T47 | SemVer prerelease ordering in the updater (HYG-04) | dup (parallel list) | Conflict: tests exist: crates/dawsu-updater/src/tests.rs:152-157; crates/dawsu-updater/src/release.rs:131. The alpha.1 report may be older than those tests |
| SRC-2026-12-05-C1 T48 | Licence audit, `cargo deny`, VST3 SDK notice (HYG-05) | dup (parallel list) | VST3 SDK section already in THIRD-PARTY-NOTICES.md:113; no deny.toml |
| SRC-2026-12-05-C1 T49 | Archive finished plans; root docs redirect to wiki | exists | docs/plans/archive/; docs/FAQ.md:3; docs/FIRST-PROJECT.md:3 |
| SRC-2026-12-05-C1 T50 | Prune merged remote branches | ask | Deletes remote refs; owner action. See A5 |
| SRC-2026-12-05-C1 T51 | Sweep `tauri|svelte|dawsu-ui` from live docs | queue | Group C hits fixed by easy wins E1-E8; outside group C docs/DEVELOPMENT.md has 15 hits, docs/PRODUCT.md and FEATURE-COVERAGE.md 2 each (STUDIO-PRODUCT-1 covers the last two) |
| SRC-2026-12-05-C1 T52 | One task per branch; tests with every fix; stop before changing `.osu` serialization or oracle results | exists | AGENTS.md merge gate and oracle rule; CLAUDE.queue.md |
| SRC-2026-12-05-C1 T53 | No idle repaint spin | exists | apps/native/src/repaint.rs:1,31 |
| SRC-2026-12-05-C1 T54 | Plain osu! words in UI | exists | AGENTS.md context pointers (docs/research before UI labels) |
| SRC-2026-12-05-C1 D1 | Doc is stale: release targets (v1.6/1.7 superseded by v2.0.0), WF-02 Node Graph, `dawsu-graph*` crates, Phases 0-2 mostly done | easy-win | E1 (status banner) |
| SRC-2026-12-05-C2 T1 | Dual zone: overview of all diffs plus active diff editor | dup | dup-of SRC-2026-12-05-C1 T40 (PL-P3-02; docs/plans/2026-12-04-p3-02b-overview-screen.md) |
| SRC-2026-12-05-C2 T2 | Pinned gold master track, SR-coloured child rows sorted by stars | dup | dup-of SRC-2026-12-05-C1 T40 (PL-P3-02 title) |
| SRC-2026-12-05-C2 T3 | Compact header: SR, name and mapper, Solo, Import Master HS, Vol, health badge | dup | dup-of SRC-2026-12-05-C1 T40 (PL-P3-02/03/04) |
| SRC-2026-12-05-C2 T4 | Overview is read-only; clicks open the diff | dup | dup-of SRC-2026-12-05-C1 T40 (PL-P3-02 title "read-only guard") |
| SRC-2026-12-05-C2 T5 | Volume heat colours on overview diamonds | exists | apps/native/src/mapset_overview.rs:508 (`rasterize_row`) |
| SRC-2026-12-05-C2 T6 | Continuous volume curves, Group edit Absolute/Relative, raster to minimal green lines | dup | dup-of SRC-2026-12-05-C1 T26 (R-P3-05-S1a, -S3 done; PL-P3-05) |
| SRC-2026-12-05-C2 T7 | Orphan/missing/clean diagnostics and a reconciliation preview with snapshot | exists | PL-P3-03; R-P3-03-S1 done |
| SRC-2026-12-05-C2 T8 | Exclusive single-diff audition (solo, master, highest SR) | exists | PL-P3-04; crates/dawsu-audio/tests/exclusive_schedule.rs |
| SRC-2026-12-05-C2 T9 | One cached texture per diff, redrawn only when dirty | exists | R-P3-02-S2 done; apps/native/src/mapset_overview.rs |
| SRC-2026-12-05-C2 T10 | shadcn zinc/slate look with Nunito Sans | reject | App uses Inter and its own chrome.rs tokens (rust/LOOK.md:139); a second style system adds upkeep |
| SRC-2026-12-05-C2 T11 | Bottom mode tabs and Playhead cluster | dup | dup-of SRC-2026-12-05-C1 T18 |
| SRC-2026-12-05-C2 D1 | Spec names a `dawsu-ui` crate (it is apps/native) and predates the P3 plans | easy-win | E2 (one-line banner) |
| SRC-2026-12-05-C3 T1 | Stay on egui 0.37 until companion crates move | exists | apps/native/Cargo.toml:20 |
| SRC-2026-12-05-C3 T2 | Before adding an egui crate, check it targets the app's egui minor | easy-win | E9 (rule line in apps/native/AGENTS.md) |
| SRC-2026-12-05-C3 T3 | `max_passes = 2` for egui_taffy layouts | reject | No egui_taffy; transport centring works without it (smoke_tests/fix09_transport_center.rs) |
| SRC-2026-12-05-C3 T4 | Stable `id_salt` on dynamic panels | exists | apps/native/src/prefs.rs:332 |
| SRC-2026-12-05-C3 T5 | Semibold/medium from one variable Inter via FontTweak | exists | rust/LOOK.md:139 |
| SRC-2026-12-05-C3 T6 | Snap hairlines with `round_to_pixel_center`; `StrokeKind::Inside` | dup (parallel list) | round_to_pixel_center gap; StrokeKind::Inside already used in apps/native/src/browser_table.rs:178 |
| SRC-2026-12-05-C3 T7 | `animate_bool_responsive` transitions | reject | No defect tied to it |
| SRC-2026-12-05-C3 T8 | eframe `inspection` feature for egui_mcp, loopback only | exists | apps/native/Cargo.toml:12; tests/ui-workbench/src/main.rs:5-6 (127.0.0.1:5719) |
| SRC-2026-12-05-C3 T9 | Register egui_mcp as a Claude MCP server (`cargo install --git`, `claude mcp add`) | ask | Installs a tool and changes agent config. See A2 |
| SRC-2026-12-05-C3 T10 | `TextEdit::event_filter` to keep timeline keys out of text fields | reject | Existing key guard keeps keys off the timeline over windows and fields (rust/MAP.md:57 batch 2); no reported leak |
| SRC-2026-12-05-C3 T11 | Mesh batching and culling | dup | dup-of SRC-2026-12-05-C1 T3 |
| SRC-2026-12-05-C3 T12 | `TextureHandle::set_partial` for a dirty measure | reject | Rows are small (2048x24); no measured need |
| SRC-2026-12-05-C3 T13 | Galley cache; lock-free telemetry; dev opt-level | dup | dup-of SRC-2026-12-05-C1 T5, T1, T45 |
| SRC-2026-12-05-C3 T14 | Profile ~440 MB idle private memory | exists | R-P2-05-S6 done; apps/native/src/gpu_memory.rs |
| SRC-2026-12-05-C3 T15 | Adopt egui_taffy, egui_flex, egui_table, egui_dock/tiles, egui_dnd, egui_animation | reject | In-house code already meets each goal: browser_table.rs:1 (Folder column), workspace_zones.rs (zones), dock.rs (grip reorder), fix09 (centring) |
| SRC-2026-12-05-C3 T16 | egui-snarl for Node Graph routing | reject | Node Graph permanently removed (CLAUDE.md guardrail 2) |
| SRC-2026-12-05-C3 T17 | Live token inspector (egui-probe style) and theme.ron reload | exists | apps/native/src/debug_drawer.rs:2,171-187 |
| SRC-2026-12-05-C3 T18 | Thread-safe toast queue | exists | apps/native/src/toasts.rs |
| SRC-2026-12-05-C3 T19 | shadcn-egui, egui_component, catppuccin, egui_colors | reject | Second style system beside chrome.rs; contrast work is the parallel list's contrast ladder |
| SRC-2026-12-05-C3 T20 | Async file pickers (rfd 0.18) so the window keeps drawing | queue | rfd pinned `=0.17.2` (apps/native/Cargo.toml:22), 38 picker call sites. See Q4 |
| SRC-2026-12-05-C3 T21 | In-app file browser (egui-file-dialog); third-party icon sets | reject | rfd plus embedded icon_data.rs cover it |
| SRC-2026-12-05-C3 T22 | Token-governance test: no raw `Color32::from_rgb` outside theme.rs | dup (parallel list) | Gap confirmed: apps/native/src/color_popover.rs has 17 uses, export.rs 15 |
| SRC-2026-12-05-C3 T23 | Penpot plus MCP design loop | reject | External account and tool; grill-with-pics and ui-workbench cover visual spec work |
| SRC-2026-12-05-C3 T24 | Zero-audio ui-workbench with fixtures, window and DPI presets | exists | tests/ui-workbench/src/main.rs:21 (zooms 1.0-2.0); tests/ui-workbench/src/fixtures.rs |
| SRC-2026-12-05-C3 T25 | Build the workbench to WebAssembly for mappers | reject | Value unclear; workbench depends on dawsu-native |
| SRC-2026-12-05-C3 T26 | subsecond hot-patching or hot-lib-reloader | reject | Patches only the tip crate, or needs `no_mangle` boundaries; Windows speed unmeasured |
| SRC-2026-12-05-C3 T27 | F12 DebugOptions drawer | exists | apps/native/src/debug_drawer.rs |
| SRC-2026-12-05-C3 T28 | rust-lld linker on Windows | exists | .cargo/config.toml:1-2 |
| SRC-2026-12-05-C3 T29 | kittest snapshot suite, kittest.toml, kitdiff, MP4 capture | exists | PL-P5-03; owner put it out of 2.0 scope (docs/plans/2026-12-04-v2-scope.md) |
| SRC-2026-12-05-C3 T30 | Serialise WARP wgpu test harnesses with a mutex | dup (parallel list) | Conflict: code has it: apps/native/src/smoke_tests/mod.rs:49-53 (`warp_snapshot_guard`) |
| SRC-2026-12-05-C3 T31 | Enforce accessible names, missing-glyph policy | reject | Owner cancelled R-UX-GATE-A11Y |
| SRC-2026-12-05-C3 T32 | Text luminance ladder, split border token | dup (parallel list) | Contrast ladder; Q-REV-2 |
| SRC-2026-12-05-C3 T33 | Dark ink on bright filled buttons and SR badges | exists | apps/native/src/schemes.rs:188-198 |
| SRC-2026-12-05-C3 T34 | P0 copy and layout: Quick Start text, Start filter collisions | dup | dup-of SRC-2026-12-05-C1 T22 |
| SRC-2026-12-05-C3 T35 | Keysounds Inspector at 0 tracks; Mixer Master clipping | dup | dup-of SRC-2026-12-05-C1 T9 |
| SRC-2026-12-05-C3 T36 | Scroll cue in Preferences General | exists | apps/native/src/prefs.rs:332 (`auto_shrink(false)`) |
| SRC-2026-12-05-C3 T37 | Fix the "Source25 lanes" typo | reject | Not reproducible: 0 hits for `Source25` in apps |
| SRC-2026-12-05-C3 T38 | Default sample-set tints on diamonds | reject | Diamonds carry volume colour; rows already take the lane colour (rust/MAP.md:25) |
| SRC-2026-12-05-C3 T39 | Tool key hints on icon-only tools | exists | `toolTitle` tooltips (rust/MAP.md:57 batch 5; apps/native/src/status.rs) |
| SRC-2026-12-05-C3 T40 | Drum Map Editor column headers | exists | roadmap-tasks.json:125 (P2-02); apps/native/src/drum_setup_table.rs |
| SRC-2026-12-05-C3 T41 | One spelling for Color/Colour in the UI | exists | UI labels use "Color" (apps/native/src/prefs.rs:40, "Custom Colors", "Lane color…") |
| SRC-2026-12-05-C3 T42 | DPI and small-window layout passes (125%, 150%, 1024 px) | exists | tests/ui-workbench/src/main.rs:21; apps/native/src/ribbon.rs:441 |
| SRC-2026-12-05-C3 T43 | egui 0.38 EmbeddedView for inline VST3 editors | reject | Waits on the 0.38 ecosystem; ADR-004 keeps the separate host |
| SRC-2026-12-05-C3 D1 | Doc lists Node Graph as current and names `dawsu-ui` | easy-win | E3 (one-line banner) |
| SRC-2026-12-05-C4 T1 | Number ADRs in order; a change gets a new superseding ADR | exists | rust/DECISIONS.md:3-4 |
| SRC-2026-12-05-C4 T2 | ADR-002 says "egui_dock for panels"; egui_dock is not a dependency (0 in Cargo.lock) | ask | Needs a superseding ADR, which is an owner decision. See A1 |
| SRC-2026-12-05-C4 T3 | Keep the VST3 host in C++ | exists | native/vst3-host/host.cpp |
| SRC-2026-12-05-C4 T4 | Prove ports with recorded cases | exists | apps/native/src/cases/*.json |
| SRC-2026-12-05-C4 T5 | Stop and report after each wave | reject | Migration finished; the queue sets the cadence now |
| SRC-2026-12-05-C5 T1 | One-command handoff gate | exists | AGENTS.md "One-command gate"; tools/verify-handoff.mjs |
| SRC-2026-12-05-C5 D1 | Dead link to docs/MASTER_ROADMAP.md (dropped in a334afe, 2026-12-04); "20 members" (Cargo.toml has 17) | easy-win | E4 |
| SRC-2026-12-05-C6 T1 | Compare region by region against reference crops | reject | Historical; the Tauri reference is gone |
| SRC-2026-12-05-C6 D1 | Dead MASTER_ROADMAP link | easy-win | E5 |
| SRC-2026-12-05-C7 T1 | Claim a unit before starting, mark done with evidence | exists | ravenseat queue (CLAUDE.queue.md) |
| SRC-2026-12-05-C7 T2 | Find why the VST3 kit preview rendered silent (-120 dBFS) | queue | Open since rust/MAP.md:51 (W4-4); no plan entry or task names it. See Q5 |
| SRC-2026-12-05-C7 T3 | Cancel for renders needs the Application off the UI thread | exists | R-UX-BOUNCE (Cancel). R-UX-BOUNCE never starts: it waits on cancelled R-UX-GATE-UITHREAD. See A4 |
| SRC-2026-12-05-C7 D1 | Dead MASTER_ROADMAP link; "19 workspace crates"; out-of-scope says mv-oracle retires with Tauri, but mv_cases still feeds it | easy-win | E6 |
| SRC-2026-12-05-C8 T1 | Numpad 1-9 live taps | reject | egui gives Numpad 1 and the number-row 1 the same key (rust/TESTS.md:69) |
| SRC-2026-12-05-C8 T2 | Toast action buttons; missing preview-skin pieces | reject | No caller needs buttons; skin pieces are cosmetic and outside v2 scope |
| SRC-2026-12-05-C8 D1 | "all 19 crates"; `smoke_tests.rs` is now a folder | easy-win | E7 |
| SRC-2026-12-05-C9 T1 | JS-to-Rust risk guide (number printing, toFixed, regex, Intl) | reject | Port finished; the JS is deleted |
| SRC-2026-12-05-C10 T1 | Re-run the oracle and commit results with every pin move | exists | AGENTS.md oracle rule; tools/lazer-oracle/README.md:27 |
| SRC-2026-12-05-C10 T2 | dawsu!'s decoder must match lazer's `--audio` figures | dup | dup-of SRC-2026-12-05-C1 T2 (Q2) |
| SRC-2026-12-05-C10 T3 | Uncommitted corpus results go under `target/` | exists | tools/lazer-oracle/README.md:17 |
| SRC-2026-12-05-C10 T4 | Leave known NuGet advisories until the pin moves | exists | tools/lazer-oracle/README.md:31 |
| SRC-2026-12-05-C11 T1 | Run Mapset Verifier as a separate process; never vendor GPL code | exists | tools/mv-oracle/README.md:5; tools/mv-oracle/server.mjs |
| SRC-2026-12-05-C11 T2 | Pin MV; accepted new issues need the owner's OK | exists | tools/mv-oracle/oracle.mjs (MV_SHA); expected-new-issues.json |
| SRC-2026-12-05-C11 T3 | README gives fixed `E:/` paths with no overrides | easy-win | E8 documents the existing overrides (MV_SOURCE_DIR, build.mjs:10; MV_ORACLE_EXE, server.mjs:8) |
| SRC-2026-12-05-C11 T4 | Temp dir `E:/dawsu-build/tmp` has no env override | queue | tools/mv-oracle/server.mjs:23. Code change, so not an easy win. See Q6 |
| SRC-2026-12-05-C11 T5 | `node --test tools/mv-oracle/oracle.test.mjs` | dup | dup-of SRC-2026-12-05-C1 T44 (Q1) |
| SRC-2026-12-05-C12 T1 | work-scout drafts proposals only; owner installs | exists | tools/work-scout/README.md:3; work-scout.agent.md:47 |
| SRC-2026-12-05-C12 T2 | Default proposals folder is an `E:/Obsidian` path on one machine | easy-win | E10 (say it is the owner's default; WORK_SCOUT_PROPOSALS_DIR overrides, tools/work-scout/run.mjs:24) |
| SRC-2026-12-05-C13 T1 | Read existing skills and proposals before proposing | exists | tools/work-scout/work-scout.agent.md:17-18 |
| SRC-2026-12-05-C13 T2 | Rank by times seen x time saved; write nothing below the bar | exists | tools/work-scout/work-scout.agent.md:21,48 |
| SRC-2026-12-05-C14 T1 | Application stays a thin orchestrator with no UI deps | exists | crates/dawsu-application/tests/architecture.rs |
| SRC-2026-12-05-C14 D1 | Lists `songs_index.rs` among the >800-LOC files; it is gone (moved to dawsu-songs) | easy-win | E11 |
| SRC-2026-12-05-C15 T1 | No allocation or locks on the audio callback | exists | crates/dawsu-audio/tests/rt_no_alloc.rs |
| SRC-2026-12-05-C15 D1 | Must-not list names `dawsu-graph*`, removed 2026-12-03 | easy-win | E12 |
| SRC-2026-12-05-C16 T1 | Kernel depends on foundation only, checked by test | exists | crates/dawsu-editor/tests/architecture.rs |
| SRC-2026-12-05-C16 D1 | Must-not list names `dawsu-graph` | easy-win | E12 |
| SRC-2026-12-05-C17 T1 | Reuse byte-identical outputs; publish with safe_write | exists | crates/dawsu-export/AGENTS.md:5 (the crate's own rule) |
| SRC-2026-12-05-C18 T1 | Live NTFS metadata checks, generation-guarded cache writes | exists | AGENTS.md NTFS rule; crates/dawsu-media-pool/AGENTS.md:5 |
| SRC-2026-12-05-C19 T1 | Songs scans on workers; test with synthetic DBs | exists | crates/dawsu-songs/AGENTS.md:5 |
| SRC-2026-12-05-C20 T1 | Pin SHA-256 and size before installing downloads | exists | crates/dawsu-stems/src/download.rs:1-4 |
| SRC-2026-12-05-C20 D1 | Must-not list names `dawsu-graph*` | easy-win | E12 |
| SRC-2026-12-05-C21 T1 | Offline updater tests; strip `\\?\` before ShellExecuteW | exists | crates/dawsu-updater/src/tests.rs:687-691 |
| SRC-2026-12-05-C22 T1 | Preset files are exactly what dawsu! writes, checked by a test | exists | crates/dawsu-hitsounding/drum-map-presets/README.md:123 |
| SRC-2026-12-05-C22 T2 | Menu paths in the README match the app | exists | apps/native/src/menus_data.rs:112,123; apps/native/src/ribbon.rs:444-445. No stale claim found |
| SRC-2026-12-05-D1 T1 | Trace every map write through dawsu-osu-format; compare a copied fixture before/after for byte preservation | exists | Full gate runs workspace tests (tools/verify-handoff.mjs:9; queue.config.json gates.full); save-pack fixtures under tests/fixtures/save-pack |
| SRC-2026-12-05-D1 T2 | Run `cargo test --locked -p dawsu-osu-format -p dawsu-hitsounding` and `-p dawsu-application --test output` for write-path changes | exists | Target exists: crates/dawsu-application/tests/output.rs; covered by `cargo test --workspace` in tools/verify-handoff.mjs:9 |
| SRC-2026-12-05-D1 T3 | Read ADR 0028/0038/0014 "in the vault" before reviewing | reject | Keep as text: ADRs live outside the repo; line already says "when available"; vault path in gitignored AGENTS.local.md |
| SRC-2026-12-05-D1 T4 | `model: sonnet` in reviewer frontmatter | ask | Contradicts CLAUDE.md:6 "Opus 5.5 for all slices and subagents" (cross-group). See scratch list (not in repo) |
| SRC-2026-12-05-D1 T5 | format-guardian as a standing reviewer for format/hitsound changes | ask | Only reachable via ship-feature:29; not a Ravenseat helper (queue.config.json `helpers` has no custom entry). See A3 |
| SRC-2026-12-05-D2 T1 | Flag extra work / missing requirements against the approved plan | exists | Queue merge ownership stop + reviewers (queue.config.json `reviewers.D`, `ownership.sharedPatchCollides`, `reviewItems.stop`) |
| SRC-2026-12-05-D2 T2 | Check crate boundaries and the 800 non-test LOC cap | exists | crates/dawsu-application/tests/architecture.rs:91 (layer deps) and :299 (LOC cap + legacy ratchet) |
| SRC-2026-12-05-D2 T3 | Flag personal machine paths (`E:/`, `C:/Users/`) committed to tracked files | queue | Nothing enforces it, and real hits exist in production/test code: crates/dawsu-application/src/lib.rs:205 (`E:/GitHub/dawsu-hitsounding-editor/...`), crates/dawsu-application/tests/drum_corpus_eval.rs:5 (`E:\GitHub\dawsu-drum-corpus`, ignores `DAWSU_DRUM_CORPUS`), .claude/hooks/reinject-state.mjs:43 (default vault path). Proposed Q1 |
| SRC-2026-12-05-D2 T4 | `model: sonnet` | dup | dup-of SRC-2026-12-05-D1 T4 |
| SRC-2026-12-05-D2 T5 | Check stale docs (FEATURE-COVERAGE, help, release notes) | exists | Invoked by .agents/skills/ship-feature/SKILL.md:29; doc rewrite tracked as STUDIO-PRODUCT-1 |
| SRC-2026-12-05-D3 T1 | Use the `gemini-api` CLI for media generation, transcription, Deep Research | reject | No project use (no hit in tools/ or docs/plans); a general third-party skill, not dawsu-specific |
| SRC-2026-12-05-D3 T2 | Install via `curl ... install.sh \| bash` | reject | Unpinned remote script; never run by agents from a doc. Data only |
| SRC-2026-12-05-D3 T3 | Keep the gemini skill in the repo at all (two identical copies) | ask | .agents/skills/gemini-api-cli/SKILL.md and .claude/skills/gemini-api-cli/SKILL.md are byte-identical, added in e2032d3. See A4 |
| SRC-2026-12-05-D4 T1 | One phase per session with `.handoff/PLAN.md` status as the handoff | exists | .gitignore:3 `/.handoff/` |
| SRC-2026-12-05-D4 T2 | Check phase runs verify-dawsu + format-guardian + scope-reviewer | exists | Links resolve: .agents/agents/format-guardian.md, .agents/agents/scope-reviewer.md, .agents/skills/verify-dawsu/SKILL.md |
| SRC-2026-12-05-D4 T3 | "Commit only on an explicit request" | easy-win | Conflicts with CLAUDE.queue.md "Commit locally for every step" for queue tracks (cross-group); scope the line to the manual flow. E3 |
| SRC-2026-12-05-D4 T4 | Structured READY PR comment for the head SHA before merge | exists | Queue path: queue.config.json `reviewers`, `reviewItems.stop: true`; non-queue PR path is text only in AGENTS.md merge gate (cross-group) |
| SRC-2026-12-05-D5 T1 | One-command gate `node tools/verify-handoff.mjs --auto [--nextest]` | exists | tools/verify-handoff.mjs:4,95,98; queue.config.json gates.full |
| SRC-2026-12-05-D5 T2 | Report corpus tests that print a skip and pass as skipped coverage | queue | Text only; a cheap check exists: count `skipped:`/`Skipping` stderr lines in the test log and print them in the gate summary. Proposed Q5 |
| SRC-2026-12-05-D5 T3 | Headless smoke tests live in `apps/native/src/smoke_tests.rs` | easy-win | Stale path: file is now the folder apps/native/src/smoke_tests/ (mod.rs + 13 files). verify-dawsu SKILL.md:29. Same error at AGENTS.md:27 (cross-group). E1 |
| SRC-2026-12-05-D5 T4 | Use `DAWSU_DRUM_CORPUS` for copied drum fixtures | exists | crates/dawsu-hitsounding/tests/drums.rs:722 (drum kit rows, not Drum Detection); drum_corpus_eval.rs:5 bypasses it, folded into Q1 |
| SRC-2026-12-05-D5 T5 | Single gate owner (implementer runs full gate once) | reject | Keep as text: duplicated verbatim at AGENTS.md:25 (cross-group); the queue enforces reuse of a green gate (queue.config.json `gateEvidence.mode: own`) |
| SRC-2026-12-05-D5 T6 | `--lib` for targeted `--release` tests so integration binaries are not rebuilt | reject | Keep as text: practice tip, no cheap check |
| SRC-2026-12-05-D5 T7 | Auto-resolve `CARGO_TARGET_DIR`, pre-start sccache, per-worktree target dir | exists | tools/verify-handoff.mjs:130-152 |
| SRC-2026-12-05-D5 T8 | Run the lazer oracle on format/timing/hitsound changes | reject | Keep as text: needs dotnet; checked-in oracle results under tests/fixtures/lazer-oracle are compared by cargo tests |
| SRC-2026-12-05-D5 T9 | `cargo check --workspace --no-default-features` (CLAUDE.md:15 lists it) | queue | Not in tools/verify-handoff.mjs, not in .github/workflows/windows-checks.yml (only :55 clippy, :59 test); only tools/setup-roadmap-harness.ps1:426 mentions it. Guards the CC BY-NC `bundle-osu-defaults` split. Proposed Q2 |
| SRC-2026-12-05-D6 T1 | Read-only crate scout with LSP, compact brief | exists | .claude/settings.json `enabledPlugins` rust-analyzer-lsp; .claude/agents/crate-scout.md:4 |
| SRC-2026-12-05-D6 T2 | Drop crate-scout and `.claude/rules/*.md` | exists | Already proposed in docs/plans/2026-12-03-roadmap-v2-autonomous-harness.md:117-120 (status draft, :3) |
| SRC-2026-12-05-D7 T1 | Independent VERDICT PASS/FAIL auditor on the diff vs slice | exists | EXECUTION-ROADMAP.md:21 invokes it; not a queue helper (see A3) |
| SRC-2026-12-05-D7 T2 | ADR 0024: dawsu-audio / dawsu-osu-format never depend on dawsu-native | exists | crates/dawsu-application/tests/architecture.rs:91-; also queue.config.json `architectureRules` |
| SRC-2026-12-05-D7 T3 | Zero heap allocation, locks or disk I/O on audio callback threads | queue | Text only (also .claude/rules/audio-realtime.md:11); an allocation-tripwire test on the callback path is the cheap-ish enforcer. Proposed Q6 (plan entry) |
| SRC-2026-12-05-D7 T4 | No Drum Detection or Node Graph code reintroduced | queue | No grep hit for a guard (`node_graph`, `drum_detect` in tests); a forbidden-identifier scan in architecture.rs is cheap. Proposed Q3 |
| SRC-2026-12-05-D7 T5 | Active hitsound sample rules: >=25 ms, <=5 ms impact, 44-byte blank | exists | crates/dawsu-application/src/sample_checks.rs:12-18, :34-40 |
| SRC-2026-12-05-D7 T6 | CC BY-NC defaults strictly behind `bundle-osu-defaults` | dup | dup-of SRC-2026-12-05-D5 T9 |
| SRC-2026-12-05-D8 T1 | Single monotonic AtomicU64 sample clock; no wall-clock on audio threads | reject | Keep as text: code uses AtomicU64 (16 files) but no cheap precise check |
| SRC-2026-12-05-D8 T2 | Subtract output latency + MP3 priming only for the visual playhead | reject | Keep as text: priming handled in crates/dawsu-audio/src/mme.rs; no cheap check |
| SRC-2026-12-05-D8 T3 | Audition priority chain `Soloed -> MasterExclusive -> HighestStarRating` | ask | No grep hit for `MasterExclusive` or `HighestStarRating` in crates/ or apps/; the rule names symbols that may not exist. See A5 |
| SRC-2026-12-05-D8 T4 | CC 123 All-Notes-Off + CC 64=0 on stop, seek, loop wrap | exists | crates/dawsu-audio-instruments/src/midi_state.rs:117,170; tests/instruments_integration.rs |
| SRC-2026-12-05-D8 T5 | Skin/default fallback samples always route dry | reject | Keep as text: no cheap check |
| SRC-2026-12-05-D8 T6 | Pre-sample CC/volume curves off the audio thread | dup | dup-of SRC-2026-12-05-D7 T3 |
| SRC-2026-12-05-D9 T1 | Mapset Overview strips cached as textures, <=0.2 ms for 8 diffs | exists | Structural proxy: apps/native/src/smoke_tests/mapset_overview.rs:128 `mapset_overview_draw_is_one_quad_per_row`; no grep hit for a 0.2 ms timing assert |
| SRC-2026-12-05-D9 T2 | `partition_point` viewport culling on all lanes | reject | Keep as text: used in 27 files; no cheap check |
| SRC-2026-12-05-D9 T3 | US spelling, no UI-system jargon in labels | queue | Text only; a cheap label scan over `ui.label/button/heading` literals in apps/native/src for Colour/popover/chip/pill/modal is feasible (current hits are ids/tests only, e.g. lane_menu.rs:493). Sibling SRC-2026-12-05-1 T26/T27 edits the same rule line 7 (cross-group). Proposed Q4 |
| SRC-2026-12-05-D9 T4 | Strip `\\?\` before rendering paths | exists | apps/native/src/prompts.rs:393-397 (display_path tests); duplicated in CLAUDE.md guardrail 4 (cross-group) |
| SRC-2026-12-05-D9 T5 | kittest 0.37.0, dt = 1/60 s, `max_failed_pixels <= 10` | easy-win | 0.37.0 at apps/native/Cargo.toml:28 and dt at apps/native/src/smoke_tests/mod.rs:143 exist; no grep hit for any pixel snapshot (`SnapshotOptions`, `failed_pixel`), which is plan PL-P5-03. Reword so the rule does not claim a threshold that does not exist yet. E4 |
| SRC-2026-12-05-D10 T1 | Untouched `.osu` lines byte-identical on Save | exists | crates/dawsu-application/src/output.rs:2611 (line-diff tests); full gate |
| SRC-2026-12-05-D10 T2 | 4-part pre-write read-back check | exists | apps/native/src/export/verify_text.rs:36 (pre-write read-back verification) |
| SRC-2026-12-05-D10 T3 | No stacked uninherited/inherited timing points, no green line before first red line, no kiai on first red line | queue | No grep hit for a check that refuses stacked timing points in output.rs/app_save_io.rs; belongs with the RC checks. Proposed Q7 (plan entry, verify first) |
| SRC-2026-12-05-D10 T4 | Preserve 5% SV muted slider/spinner ends; explicit slider-end samplesets | reject | Keep as text here; behaviour is oracle-tested via tests/fixtures/lazer-oracle |
| SRC-2026-12-05-D10 T5 | Single-index co-occurrence packing with fallback | exists | crates/dawsu-hitsounding/src/index_packing.rs |
| SRC-2026-12-05-D10 T6 | Active hitsounds WAV/OGG only (never MP3), <=48 kHz, no unused files | queue | sample_checks.rs:33-44 has no MP3 or sample-rate variant; apps/native/src/inspector.rs:595 lets a lane pick `.mp3` with no warning. Unused files: opt-in cleanup exists (crates/dawsu-application/src/export.rs:50,124). Proposed Q8 |
| SRC-2026-12-05-D11 T1 | Whole file | dup | dup-of SRC-2026-12-05-D3 (byte-identical copy) |
| SRC-2026-12-05-D12 T1 | Board docs | exists | Verbatim Ravenseat 0.21.0 (diff 0 vs plugin cache) |
| SRC-2026-12-05-D13 T1 | Catalog docs | exists | Verbatim 0.21.0 |
| SRC-2026-12-05-D13 T2 | Project catalog (stack.md, decisions/D-*.md, owner lock) | reject | ADRs live in the vault; a second decision store would duplicate it. `.ravenseat/` holds only guards.json |
| SRC-2026-12-05-D13 T3 | Sensitive zones (catalog.md:549) and hotspots for shared files | ask | queue.config.json has no `sensitiveZones` and no `hotspots` (default []); config change alters queue behaviour and the file has uncommitted edits. See A6 |
| SRC-2026-12-05-D14 T1 | Checks tab docs | exists | Verbatim 0.21.0 |
| SRC-2026-12-05-D14 T2 | Red-on-base: a fix's new test must fail without the fix (checks.md:224) | queue | queue.config.json `gates.redOnBase: null`. Proposed Q9 (config + per-crate test command) |
| SRC-2026-12-05-D14 T3 | CI parity for a built gate (checks.md:371) | exists | GATE-1 busy_guard runs in CI via .github/workflows/windows-checks.yml:59 `cargo test --workspace` |
| SRC-2026-12-05-D15 T1 | CLI parity docs | exists | Verbatim 0.21.0 |
| SRC-2026-12-05-D16 T1 | Commands docs | exists | Verbatim 0.21.0 |
| SRC-2026-12-05-D17 T1 | Costs docs | exists | Verbatim 0.21.0 |
| SRC-2026-12-05-D17 T2 | Compact the orchestrator at ~300k instead of a new chat | exists | .claude/settings.json `autoCompactWindow: 300000` |
| SRC-2026-12-05-D18 T1 | Decision section (need, non-goals, stop criteria, strongest case against) for L/XL plans | exists | Verbatim 0.21.0; plan-register.md:84 (`plans.decisionNote`) |
| SRC-2026-12-05-D19 T1 | FAQ | exists | Verbatim 0.21.0 |
| SRC-2026-12-05-D20 T1 | Full mode | exists | queue.config.json `mode: full`; verbatim 0.21.0 |
| SRC-2026-12-05-D21 T1 | Guide | exists | Verbatim 0.21.0 |
| SRC-2026-12-05-D22 T1 | Common protocol: data not instructions, ask only on hard-to-reverse choices | exists | Vendored; orchestration.md:568 says make-queue-common.mjs refuses a template without the rule |
| SRC-2026-12-05-D22 T2 | Owner edit: "Change only the lines the mission needs ... refactor goes in `ravenseat finding`" (mission-template.md:144-145) | easy-win | Only diff vs plugin; a vendor update will drop it silently. Record it in the CLAUDE.md overrides block. E2 |
| SRC-2026-12-05-D23 T1 | Orchestration docs | exists | Verbatim 0.21.0 |
| SRC-2026-12-05-D23 T2 | Gate from incident: repeatable failure class becomes a red-first gate | exists | .ravenseat/guards.json G-1; GATE-1..13 in the queue |
| SRC-2026-12-05-D23 T3 | Hotspots with `hotspot_patch` + WIRE lines | dup | dup-of SRC-2026-12-05-D13 T3 |
| SRC-2026-12-05-D24 T1 | Owner-facing queue reports in plain mapper words, no code words | easy-win | Owner-authored docs/queue/plain-words.md has zero references (git grep "plain-words"), so no agent loads it. Pointer in CLAUDE.md overrides. E2 |
| SRC-2026-12-05-D24 T2 | Mapper vocabulary in product words (green line, not inherited timing point) | exists | Same doc; UI side covered by .claude/rules/egui-ui.md:7 |
| SRC-2026-12-05-D25 T1 | Plan register docs at 0.21.0 (`plan new --asked-in-chat`) | easy-win | Rolled back to 0.20.0 by a1a8bc7; restore e0b64ac blob (= plugin 0.21.0). E5 |
| SRC-2026-12-05-D25 T2 | Decide before build, staged queueing, devil's advocate | exists | Vendored; enforced by `ravenseat plan` |
| SRC-2026-12-05-D26 T1 | Queue docs at 0.21.0 (GONE line, saveUncommitted, awayLoop, groupQuestions) | easy-win | Rolled back to 0.20.0 by a1a8bc7 while plugin 0.21.0 is installed. E5 |
| SRC-2026-12-05-D26 T2 | `privatePaths` for the owner's private files | ask | queue.config.json `privatePaths: []`; AGENTS.local.md is gitignored (.gitignore:8) but not listed. See A6 |
| SRC-2026-12-05-D26 T3 | Instruction size advice (200 lines / 40k chars) | exists | queue.config.json `instructionSize` |
| SRC-2026-12-05-D26 T4 | CLAUDE.queue.md and deleted agents (advisor, 4 studio agents) lost in the same snapshot | ask | git show --stat a1a8bc7; STUDIO-* tasks name the studio agent files. See A1 |
| SRC-2026-12-05-D27 T1 | Red-team docs | exists | Verbatim 0.21.0 |
| SRC-2026-12-05-D28 T1 | Why I built it | reject | Narrative, no action |

## Sources

- SRC-2026-12-05-1 — "Inside osu! and the Craft of Hitsounding" (owner research doc), docs/research/osu-community-and-hitsounding-needs.md, mined 2026-12-05, 35 tactics: 22 exists (15 built, 3 partial, 4 planned only), 0 dup, 5 easy-win, 4 queue, 1 ask, 3 reject.
- SRC-2026-12-05-A1: AGENTS.md, repo, 2026-12-05. 21 tactics: 14 exists, 3 easy-win, 3 queue, 1 reject.
- SRC-2026-12-05-A2: CHANGELOG.md (open items only), repo, 2026-12-05. 4 tactics: 3 exists, 1 queue.
- SRC-2026-12-05-A3: CLAUDE.md, repo, 2026-12-05. 4 tactics: 3 exists, 1 queue. The E:/ path was removed in committed 87c79ba (HEAD copy is clean).
- SRC-2026-12-05-A4: CLAUDE.queue.md, repo, 2026-12-05. 2 tactics: 2 exists.
- SRC-2026-12-05-A5: EXECUTION-ROADMAP.md, repo, 2026-12-05. 8 tactics: 5 exists, 2 dup, 1 queue.
- SRC-2026-12-05-A6: README.md, repo, 2026-12-05. 1 tactic: 1 ask.
- SRC-2026-12-05-A7: THIRD-PARTY-NOTICES.md, repo, 2026-12-05. 4 tactics: 1 exists, 2 easy-win, 1 queue.
- SRC-2026-12-05-A8: apps/native/AGENTS.md, repo, 2026-12-05. 4 tactics: 1 exists, 2 easy-win, 1 dup.
- SRC-2026-12-05-A9: assets/osu-defaults-cc-by-nc/README.md (read with git show; the folder is read-denied), repo, 2026-12-05. 2 tactics: 1 exists, 1 queue.
- SRC-2026-12-05-A10: docs/DESIGN.md, repo, 2026-12-05. 2 tactics: 2 dup.
- SRC-2026-12-05-A11: docs/DEVELOPMENT.md, repo, 2026-12-05. 3 tactics: 2 dup, 1 ask.
- SRC-2026-12-05-A12: docs/FAQ.md, repo, 2026-12-05. 1 tactic: 1 exists.
- SRC-2026-12-05-A13: docs/FEATURE-COVERAGE.md, repo, 2026-12-05. 6 tactics: 6 dup (5 are scope additions to STUDIO-PRODUCT-1).
- SRC-2026-12-05-A14: docs/FIRST-PROJECT.md, repo, 2026-12-05. 1 tactic: 1 exists.
- SRC-2026-12-05-A15: docs/PRODUCT.md, repo, 2026-12-05. 1 tactic: 1 dup.
- SRC-2026-12-05-A16: docs/coverage.md, repo, 2026-12-05. 4 tactics: 2 queue, 2 reject.
- SRC-2026-12-05-A17: docs/wiki/Drums-Stems-and-Keysounds.md, repo, 2026-12-05. 7 tactics: 5 exists, 2 queue.
- SRC-2026-12-05-A18: docs/wiki/FAQ.md, repo, 2026-12-05. 4 tactics: 4 exists.
- SRC-2026-12-05-A19: docs/wiki/First-Project.md, repo, 2026-12-05. 5 tactics: 3 exists, 1 easy-win, 1 dup.
- SRC-2026-12-05-A20: docs/wiki/Reporting-Bugs.md, repo, 2026-12-05. 3 tactics: 3 exists.
- SRC-2026-12-05-A21: docs/wiki/Setting-Up.md, repo, 2026-12-05. 6 tactics: 3 exists, 3 easy-win.
- SRC-2026-12-05-A22: docs/wiki/Shared-Base-and-Export.md, repo, 2026-12-05. 4 tactics: 2 exists, 2 easy-win.
- SRC-2026-12-05-B1 — docs/plans/2026-12-03-p2-02-workspace-declutter.md, repo doc, 2026-12-05, 9 tactics: 6 exists, 1 easy-win, 1 queue, 1 reject
- SRC-2026-12-05-B2 — docs/plans/2026-12-03-roadmap-v2-autonomous-harness.md, repo doc, 2026-12-05, 11 tactics: 4 exists, 1 easy-win, 5 ask, 1 reject
- SRC-2026-12-05-B3 — docs/plans/2026-12-04-i129-drum-map-samples-and-presets.md, repo doc, 2026-12-05, 7 tactics: 4 exists, 1 easy-win, 1 ask, 1 reject
- SRC-2026-12-05-B4 — docs/plans/2026-12-04-p2-03-split-ruler-cycle-wrap.md, repo doc, 2026-12-05, 8 tactics: 4 exists, 1 easy-win, 1 queue, 1 ask, 1 reject
- SRC-2026-12-05-B5 — docs/plans/2026-12-04-p2-04-multi-lane-editing.md, repo doc, 2026-12-05, 8 tactics: 5 exists, 1 easy-win, 1 ask, 1 reject
- SRC-2026-12-05-B6 — docs/plans/2026-12-04-p2-05-timeline-perf-phase2-gate.md, repo doc, 2026-12-05, 6 tactics: 4 exists, 1 easy-win, 1 reject
- SRC-2026-12-05-B7 — docs/plans/2026-12-04-p3-01-multi-diff-export-review.md, repo doc, 2026-12-05, 8 tactics: 5 exists, 2 queue, 1 reject
- SRC-2026-12-05-B8 — docs/plans/2026-12-04-p3-02-mapset-overview.md, repo doc, 2026-12-05, 8 tactics: 3 exists, 1 easy-win, 2 queue, 1 ask, 1 reject
- SRC-2026-12-05-B9 — docs/plans/2026-12-04-p3-02b-overview-screen.md, repo doc, 2026-12-05, 5 tactics: 3 exists, 1 easy-win, 1 reject
- SRC-2026-12-05-B10 — docs/plans/2026-12-04-p3-03-cross-diff-integrity.md, repo doc, 2026-12-05, 7 tactics: 3 exists, 1 dup, 1 easy-win, 1 queue, 1 ask
- SRC-2026-12-05-B11 — docs/plans/2026-12-04-p3-04-audition-sections.md, repo doc, 2026-12-05, 9 tactics: 4 exists, 1 dup, 1 easy-win, 2 queue, 1 ask
- SRC-2026-12-05-B12 — docs/plans/2026-12-04-p3-05-volume-automation.md, repo doc, 2026-12-05, 9 tactics: 2 exists, 1 easy-win, 2 queue, 2 ask, 2 reject
- SRC-2026-12-05-B13 — docs/plans/2026-12-04-v2-scope.md, repo doc, 2026-12-05, 5 tactics: 2 exists, 1 dup, 1 easy-win, 1 ask
- SRC-2026-12-05-B14 — docs/plans/2026-12-05-p3-02c-overview-export.md, repo doc, 2026-12-05, 5 tactics: 4 exists, 1 ask
- SRC-2026-12-05-B15 — docs/plans/archive/2026-11-30-native-editor-thread.md, repo doc, 2026-12-05, 2 tactics: 2 exists
- SRC-2026-12-05-B16 — docs/plans/archive/2026-12-02-beta-release-polish.md, repo doc, 2026-12-05, 4 tactics: 4 exists
- SRC-2026-12-05-B17 — docs/plans/archive/2026-12-02-cubase-volume-smart-controls.md, repo doc, 2026-12-05, 3 tactics: 3 exists
- SRC-2026-12-05-B18 — docs/plans/archive/2026-12-02-vst3-scan-disable-allowlist.md, repo doc, 2026-12-05, 2 tactics: 1 easy-win, 1 ask
- SRC-2026-12-05-C1: docs/research/polish-manifesto-and-roadmap.md, "Polish Manifesto & Master Engineering Roadmap", repo doc, mined 2026-12-05. 55 rows: 1 easy-win, 3 queue, 2 ask, 8 dup (parallel list), 38 exists, 3 reject.
- SRC-2026-12-05-C2: docs/research/mapset-as-tracks-overview-spec.md, Mapset-as-Tracks Overview engineering spec, repo doc, mined 2026-12-05. 12 rows: 1 easy-win, 6 dup, 4 exists, 1 reject.
- SRC-2026-12-05-C3: docs/research/egui-ui-polish.md, egui libraries and polish research, repo doc, mined 2026-12-05. 44 rows: 2 easy-win, 1 queue, 1 ask, 4 dup (parallel list), 4 dup, 17 exists, 15 reject.
- SRC-2026-12-05-C4: rust/DECISIONS.md, migration ADR-001 to ADR-007, mined 2026-12-05. 5 rows: 1 ask, 3 exists, 1 reject.
- SRC-2026-12-05-C5: rust/HANDOFF.md, workspace handoff, mined 2026-12-05. 2 rows: 1 easy-win, 1 exists.
- SRC-2026-12-05-C6: rust/LOOK.md, visual parity log, mined 2026-12-05. 2 rows: 1 easy-win, 1 reject.
- SRC-2026-12-05-C7: rust/MAP.md, migration log, mined 2026-12-05. 4 rows: 1 easy-win, 1 queue, 2 exists.
- SRC-2026-12-05-C8: rust/TESTS.md, ported test matrix, mined 2026-12-05. 3 rows: 1 easy-win, 2 reject.
- SRC-2026-12-05-C9: rust/research/analyze-2026-11-29.md, rust-anything analysis, mined 2026-12-05. 1 row: 1 reject.
- SRC-2026-12-05-C10: tools/lazer-oracle/README.md, mined 2026-12-05. 4 rows: 1 dup, 3 exists.
- SRC-2026-12-05-C11: tools/mv-oracle/README.md, mined 2026-12-05. 5 rows: 1 easy-win, 1 queue, 1 dup, 2 exists.
- SRC-2026-12-05-C12: tools/work-scout/README.md, mined 2026-12-05. 2 rows: 1 easy-win, 1 exists.
- SRC-2026-12-05-C13: tools/work-scout/work-scout.agent.md, mined 2026-12-05. 2 rows: 2 exists.
- SRC-2026-12-05-C14 to C21: crates/{dawsu-application,dawsu-audio,dawsu-editor,dawsu-export,dawsu-media-pool,dawsu-songs,dawsu-stems,dawsu-updater}/AGENTS.md, mined 2026-12-05. 12 rows: 4 easy-win, 8 exists.
- SRC-2026-12-05-C22: crates/dawsu-hitsounding/drum-map-presets/README.md, mined 2026-12-05. 2 rows: 2 exists.
- SRC-2026-12-05-D1 — .agents/agents/format-guardian.md, repo, 2026-12-05, 5 tactics: 2 exists, 1 reject, 2 ask
- SRC-2026-12-05-D2 — .agents/agents/scope-reviewer.md, repo, 2026-12-05, 5: 3 exists, 1 queue, 1 dup
- SRC-2026-12-05-D3 — .agents/skills/gemini-api-cli/SKILL.md, repo (third-party), 2026-12-05, 3: 2 reject, 1 ask
- SRC-2026-12-05-D4 — .agents/skills/ship-feature/SKILL.md, repo, 2026-12-05, 4: 3 exists, 1 easy-win
- SRC-2026-12-05-D5 — .agents/skills/verify-dawsu/SKILL.md, repo, 2026-12-05, 9: 3 exists, 2 queue, 1 easy-win, 3 reject
- SRC-2026-12-05-D6 — .claude/agents/crate-scout.md, repo, 2026-12-05, 2: 2 exists
- SRC-2026-12-05-D7 — .claude/agents/spec-auditor.md, repo, 2026-12-05, 6: 3 exists, 2 queue, 1 dup
- SRC-2026-12-05-D8 — .claude/rules/audio-realtime.md, repo, 2026-12-05, 6: 1 exists, 3 reject, 1 ask, 1 dup
- SRC-2026-12-05-D9 — .claude/rules/egui-ui.md, repo, 2026-12-05, 5: 2 exists, 1 queue, 1 easy-win, 1 reject
- SRC-2026-12-05-D10 — .claude/rules/osu-format-rc.md, repo, 2026-12-05, 6: 3 exists, 2 queue, 1 reject
- SRC-2026-12-05-D11 — .claude/skills/gemini-api-cli/SKILL.md, repo, 2026-12-05, 1: 1 dup
- SRC-2026-12-05-D12 — docs/queue/board.md, vendored Ravenseat 0.21.0, 2026-12-05, 1: 1 exists
- SRC-2026-12-05-D13 — docs/queue/catalog.md, vendored 0.21.0, 2026-12-05, 3: 1 exists, 1 reject, 1 ask
- SRC-2026-12-05-D14 — docs/queue/checks.md, vendored 0.21.0, 2026-12-05, 3: 2 exists, 1 queue
- SRC-2026-12-05-D15 — docs/queue/cli-parity.md, vendored 0.21.0, 2026-12-05, 1: 1 exists
- SRC-2026-12-05-D16 — docs/queue/commands.md, vendored 0.21.0, 2026-12-05, 1: 1 exists
- SRC-2026-12-05-D17 — docs/queue/costs.md, vendored 0.21.0, 2026-12-05, 2: 2 exists
- SRC-2026-12-05-D18 — docs/queue/decision-note.md, vendored 0.21.0, 2026-12-05, 1: 1 exists
- SRC-2026-12-05-D19 — docs/queue/faq.md, vendored 0.21.0, 2026-12-05, 1: 1 exists
- SRC-2026-12-05-D20 — docs/queue/full-mode.md, vendored 0.21.0, 2026-12-05, 1: 1 exists
- SRC-2026-12-05-D21 — docs/queue/guide.md, vendored 0.21.0, 2026-12-05, 1: 1 exists
- SRC-2026-12-05-D22 — docs/queue/mission-template.md, vendored 0.21.0 + 2 owner lines, 2026-12-05, 2: 1 exists, 1 easy-win
- SRC-2026-12-05-D23 — docs/queue/orchestration.md, vendored 0.21.0, 2026-12-05, 3: 2 exists, 1 dup
- SRC-2026-12-05-D24 — docs/queue/plain-words.md, owner-authored, 2026-12-05, 2: 1 easy-win, 1 exists
- SRC-2026-12-05-D25 — docs/queue/plan-register.md, vendored but at 0.20.0, 2026-12-05, 2: 1 easy-win, 1 exists
- SRC-2026-12-05-D26 — docs/queue/queue.md, vendored but at 0.20.0, 2026-12-05, 4: 1 easy-win, 1 exists, 2 ask
- SRC-2026-12-05-D27 — docs/queue/redteam.md, vendored 0.21.0, 2026-12-05, 1: 1 exists
- SRC-2026-12-05-D28 — docs/queue/why-i-built-it.md, vendored 0.21.0, 2026-12-05, 1: 1 reject

Notes for the 2026-12-05 run:

- Line numbers are from that day. Some of the plans and research notes were shortened on 2026-12-25 or are gone; their older text is in commit edda3c21.
- Group ids: SRC-2026-12-05-1 is the community research doc; A = repo root docs and wiki, B = `docs/plans/`, C = `docs/research/`, `rust/`, `tools/` READMEs and crate `AGENTS.md`, D = agent rules, agents, skills and `docs/queue/`.
- E/Q/K/A ids in the Where / why column point at that run's scratch lists (not in repo). The easy wins were applied on branch `docs/idea-mine-2026-12-05`.
- In groups A and B, `dup` means an existing queue task or plan entry already owns the tactic; `dup (parallel list)` in group C means a gap already listed by a parallel session.
