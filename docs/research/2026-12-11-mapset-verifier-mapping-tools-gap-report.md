# Gap report: Mapset Verifier + Mapping Tools vs dawsu!

Date: 2026-12-11. Read-only comparison. Sources:

- **MV** = Mapset Verifier 2.3.0-beta.1 (`F:\MapsetVerifier-2.3.0-beta.1\MapsetVerifier-2.3.0-beta.1\`), GPL-3.0 + BASS exception.
- **MT** = Mapping Tools 2.0.9 (`F:\Mapping_Tools-2.0.9\Mapping_Tools-2.0.9\`), MIT.
- **dawsu** = this repo. `HS` = `crates/dawsu-hitsounding/src`, `APP` = `crates/dawsu-application/src`.

## Licence rules that decide what can be copied

| Source | Licence | Can we copy code? |
|---|---|---|
| MT | MIT | **Yes.** Translate to Rust freely. Keep the MIT notice; `THIRD-PARTY-NOTICES.md` already has a Mapping Tools section (line 68) — extend it with each new file that follows MT. |
| MV | GPL-3.0 | Legally compatible with dawsu's GPL-3.0-or-later, **but the project rule forbids it**: `tools/mv-oracle/README.md:5` says "Do not copy MV source or message text into dawsu! code." So MV is a **behaviour spec only**: reimplement the rule from the Ranking Criteria and the numbers below, write our own wording, and keep using `tools/mv-oracle` to check that we agree with MV. Changing that rule is an owner decision. |

Excluded on purpose:

- MT **Hitsound Preview Helper**: it sets hitsounds automatically from playfield zones. That is automated hitsound placement, which the osu! Ranking Criteria (RC) forbids (see AGENTS guardrail 2).
- MT **Timing Copier** and **resnap**: mapping tools, not hitsounding.
- MT **SF2 renderer** and **pitch shift**: `dawsu-audio-instruments` already covers SF2. Add pitch shift only if users ask for it.

## Ranked gaps

The ranking is value to hitsounders × how cheap it is. Effort: S is under 1 day, M is 1-3 days, L is more than 3 days.

| # | Gap | What dawsu has now | Port from | Effort |
|---|---|---|---|---|
| 1 | **Cross-difficulty hitsound consistency in the UI** | `HS/integrity.rs:42-180` is done and tested but not wired up (FEATURE-COVERAGE.md:18) | MV `C/AllModes/HitSounds/CheckHitSoundConsistency.cs` (behaviour: ±2 ms match; Warning if more than half the other difficulties have the addition, otherwise Minor; "Unique" difficulty rule: ≥8 events, rel > avg and rel > events/4) | S-M |
| 2 | **Live Ranking Criteria panel: rules that use data dawsu already parses** | Problem strip and F8 (`APP/problems.rs`) only show save problems | MV behaviour (see the table below) | M |
| 3 | **Unused green lines** (lines that no sample resolves to) | `HS/cleanup.rs` removes only lines that repeat the values already in force | MT `Core/Tools/MapCleaner/MapCleanerEngine.cs:19-226` (rebuilds the timing points and keeps only the ones that change something); MV `CheckUnusedLines.cs` (behaviour) | M |
| 4 | **Missing custom-sample warning** (a custom index silently falls back to the skin) | detection helpers in `HS/rules.rs:180,187`; no warning shown | MV `C/Mania/HitSounds/CheckMissingHitSoundFiles.cs` (behaviour: only index ≥2 with a non-Auto set expects a file; report the first use only) | S |
| 5 | **Stereo imbalance check** | absent | MV `CheckHitSoundImbalance.cs` (behaviour: stereo only; Warning if one channel is silent or the peak-sum ratio is ≥2; a frequency score decides Warning vs Minor) | S-M |
| 6 | **Wire `CustomIndexPool` / `assign_longest_runs` into export** | `HS/index_packing.rs:184-248`, unit tests only | MT `HitsoundStudioEngine.cs:171-204, 367-438` (Optimize → **Prune** → GiveIndices → MatchPackages). Compare: dawsu may lack the **Prune** step (drop any index that is not the only fit for at least one requirement). | M-L |
| 7 | **Byte-identical sample files count as one** (no needless index switches) | only the browser has fingerprint similarity (`dawsu-sample-analysis/src/sample_fingerprint.rs:69`) | MT `PhysicalMapCleanerSampleService.cs:28-55` (SHA-256 of the file → canonical path) | S |
| 8 | **Non-destructive "unused files" warning** | the sweep (`APP/sweep.rs`) and archive (`APP/export_manifest.rs:93`) act, but never just warn | MV `BeatmapSet.IsFileUsed` :279 + `SkinStatic.IsUsed` :764 (behaviour: conditional skin lists, e.g. countdown sounds count only if countdown is on, `section*` only if there are breaks, spinner sounds only if there are spinners) | M |
| 9 | **Loud slider ticks** (H/I/X) | absent | MV `C/Standard/HitSounds/CheckLoudSliderTicks.cs` (behaviour: tick loudness × volume / max edge loudness ≥ 0.75; loudness = RMS over the loudest 50 ms window) | S |
| 10 | **Common finish** | absent | MV `CheckCommonFinish.cs` (behaviour: frequency score ≥9, or used once per ≤3000 ms of drain time; MV's text wrongly says 2 s) | S |
| 11 | **Mania: same sample twice in a chord, storyboard sound a note could play** | `APP/chord_check.rs` covers part of the first | MV `C/Mania/HitSounds/CheckDoubleHitSounds.cs`, `CheckManiaStoryHitSounds.cs` | S |
| 12 | **osu! volume curve in mix balancing** | needs a check: does `dawsu-export/src/mixdown.rs` use linear gain? | MT `Core/Audio/AudioVolume.cs` (`ToAmplitude`) + `HitsoundStudioEngine.BalanceVolumes` :105-159 | S |

### Rule set for gap #2 (live Ranking Criteria panel)

All of these need only the `.osu` data and the sample-check data that dawsu already has:

| Rule | Behaviour (MV numbers, reimplement) | MV file (reference only) |
|---|---|---|
| Low-volume hitsounds | effective volume = max(vol, 5). Heads: Warning ≤10%, Minor ≤20%. Reverses: Warning ≤10%. Tails and ticks: Minor ≤10%. | `HitSounds/CheckMuted.cs` |
| Long periods without hitsounds | gap score = time + 200 × objects passed. Problem: total >30000 and time >36000 and object score >1600. Warning: total >10000 and time >12000 and object score >400. Breaks and spinners are excluded. | `HitSounds/CheckHitSounds.cs` |
| Invalid line volume | <5 or >100 = Problem | `Timing/CheckInvalidVolume.cs` |
| Concurrent lines | same type at the same offset = Problem. A red and a green line at the same offset with different kiai/volume/set/index = Minor. | `Timing/CheckConcurrentLines.cs` |
| Storyboard hitsounds | each `Sample` event = Warning (not mania) | `Events/CheckStoryHitSounds.cs` |
| Hitsound difficulty present | difficulty name matches `hit.*sound` or `_hs_` | `Files/CheckHitsoundDiff.cs` |
| 0-byte files | non-`.osu` file of 0 bytes = Problem | `Files/CheckZeroBytes.cs` |
| Samples match playback rate | inconsistent across difficulties of the same mode = Warning | `Settings/CheckSamplesMatchPlaybackRate.cs` |

dawsu already covers these MV rules in `APP/sample_checks.rs` / `format_rules.rs`: length <25 ms, delay, silent file not 44 bytes, MP3 on an active edge, sample rate >48 kHz. One difference: dawsu's delay rule is "time to 50% of peak >5 ms". MV uses an accumulator (`s += |peak|`, decays `×0.95`/ms, stops at max/2; pure silence counts separately). The two can disagree on soft attacks; cross-check with `tools/mv-oracle` before changing anything.

## Code that can be copied straight from Mapping Tools (MIT)

These are pure C# with no UI or I/O. Each one translates to Rust almost line for line.

| MT file | What it gives dawsu | Lines | Fits in |
|---|---|---|---|
| `Core/Audio/AudioVolume.cs` | osu! volume to amplitude curve: `v<0.05 ? h/0.05·v : 0.995·v^1.5+0.005`, `h = 0.995·0.05^1.5+0.005`, and its inverse | ~20 | `dawsu-audio` or `dawsu-export` |
| `Core/Tools/MapCleaner/MapCleanerEngine.cs` + `Core/BeatmapHelper/TimingPointChange.cs:40-118` | rebuild-and-keep-only-effective timing points; fuzz 2 ms for hitsound lines, 0.4 ms for SV | ~400 | `HS/cleanup.rs` (as a second mode) |
| `Core/Tools/HitsoundStudio/HitsoundStudioEngine.cs:171-204, 367-438` | Optimize / Prune / GiveIndices / MatchPackages; the reference for wiring `CustomIndexPool` | ~150 | `HS/index_packing.rs` (compare first, copy only the Prune step if it is missing) |
| `Core/HitsoundStuff/SampleGeneratingArgsComparer.cs:30-65` | equality of sample identities with ε = 1e-7 (path, volume, pan, pitch) | ~40 | `HS/index_packing.rs` |
| `Core/Tools/HitsoundStudio/HitsoundStudioEngine.cs:105-159` (`BalanceVolumes`) | one green-line volume per hit; each sample scaled through the osu! curve | ~55 | `dawsu-export/src/mixdown.rs` |
| `Core/Audio/Effects/SoftLimiterEffect.cs` | soft-knee limiter (`amp_db=8.6562`, knee `1.017·o - 0.025·o²`, brickwall default -0.1) | ~60 | `dawsu-export` mixdown, if it has no limiter. Sanitise NaN/Inf before and after (AGENTS rule). |
| `Infrastructure/.../PhysicalMapCleanerSampleService.cs:28-55` | SHA-256 → canonical sample path | ~30 | `dawsu-media-pool` or `APP` |

**Not worth copying:**

- MT `ZipLayers`: greedy and order-dependent, and dawsu's decompile is already better.
- MT "copy to slider ticks" via generated `slidertick` samples plus +5 ms revert lines: dawsu deliberately uses timed storyboard samples (`HS/copy_slider.rs`). Revisit only if users ask.

## Brainstorm: ideas beyond a straight port

1. **One "Ranking Criteria" lens** in the Problem strip. Save problems, sample checks and gap #2 rules share one list with Problem/Warning/Minor badges, and F8 steps through all of them. The `tools/mv-oracle` test then asserts parity with MV per rule.
2. **Click-to-fix where it is safe and RC-legal.** Each fix stays a user click, never automatic:
   - Low volume: show the line.
   - Missing file: offer the skin fallback or the browser.
   - Unused line: remove it through the cleanup path.
   - Imbalance: the Sample Editor gets a "centre / mono" fix next to its existing pad/trim auto-fixes.
3. **Consistency heat strip** on the Mapset-as-Tracks overview, from `integrity::check`: red ticks where a difficulty misses a whistle/finish/clap that most other difficulties have.
4. **Pre-export gate.** The Export review shows a count of MV-equivalent Problems before writing `.osz`. It reuses `APP/verdict.rs`.
5. **"Why is this line here?" inspector.** It uses the same resolution as gap #3 (which samples resolve to this green line) and turns the unused-lines check into teaching.

## Corrections (2026-12-22 port audit)

- **#6:** the export already packs indexes, through `allocate_roles_packed` in `mix_index.rs`. Wiring up `CustomIndexPool` with a Prune step is low value: Prune helped in 1.2% of made-up cases (no real maps were tried).
- **#12:** do not change the volume curve without a recording from osu!. Which curve osu!stable uses is still open.
- **#3:** port it as delete-only. Map Cleaner rebuilds all timing lines, which breaks the rule that untouched lines stay byte-identical.
