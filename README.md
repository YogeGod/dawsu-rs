<div align="center">

<img src="docs/screenshots/readme/logo.png" alt="dawsu! logo" width="96" height="96">

<h1>dawsu!</h1>

<p><b>A hitsound and keysound editor for osu! mappers.</b></p>

<p>
Put your samples on a real timeline, right under your circles and waveform. Draw hits where you hear them, spread them across every diff without the 18K mania workaround, and listen to the result before a single <code>.osu</code> file changes.
</p>

<p>
<a href="https://github.com/YogeGod/dawsu-rs/releases"><img alt="Latest release" src="https://img.shields.io/github/v/release/YogeGod/dawsu-rs?include_prereleases&amp;label=download&amp;style=flat-square&amp;logo=github&amp;logoColor=ffffff&amp;color=ff66aa&amp;labelColor=1b1b1e"></a>
<a href="#install"><img alt="Windows x64" src="https://img.shields.io/badge/platform-Windows%20x64-4fc3f7?style=flat-square&amp;labelColor=1b1b1e"></a>
<a href="#works-with-osu"><img alt="For osu!stable and osu!lazer" src="https://img.shields.io/badge/osu!-stable%20%2B%20lazer-ff66aa?style=flat-square&amp;logo=osu&amp;logoColor=ffffff&amp;labelColor=1b1b1e"></a>
<a href="LICENSE"><img alt="License: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-4fc3f7?style=flat-square&amp;labelColor=1b1b1e"></a>
</p>

<p>
<a href="https://github.com/YogeGod/dawsu-rs/releases"><b>Download</b></a> &nbsp;·&nbsp;
<a href="docs/wiki/Guided-Tour.md"><b>Guided Tour (24 Steps)</b></a> &nbsp;·&nbsp;
<a href="docs/wiki/Extended-Tour.md"><b>Extended Tour (32 Steps)</b></a> &nbsp;·&nbsp;
<a href="docs/wiki/First-Project.md">First project</a> &nbsp;·&nbsp;
<a href="docs/wiki/FAQ.md">FAQ</a> &nbsp;·&nbsp;
<a href="CHANGELOG.md">Changelog</a> &nbsp;·&nbsp;
<a href="docs/wiki/Reporting-Bugs.md">Report a bug</a>
</p>

<br>

<a href="docs/media/dawsu-first-look.mp4"><img src="docs/screenshots/readme/first-look-poster.jpg" alt="Still from the dawsu! first look video: the osu! editor and dawsu! side by side, playing in sync" width="100%"></a>

<sub>▶ <a href="docs/media/dawsu-first-look.mp4"><b>Watch the 1:24 first look</b></a>: a ranked map hitsounded from start to finish, with osu! synced live next to dawsu!.</sub>

<br><br>

<img src="docs/screenshots/readme/drums-mixer.png" alt="The dawsu! timeline in Drums view: hit circles over the song waveform, color-coded sample lanes in the middle, and the live Mixer with peak meters underneath" width="100%">

<sub>Your circles and waveform up top, color-coded sample lanes in the middle, and the live Mixer underneath.</sub>

</div>

<br>

> [!NOTE]
> **2.5 Beta (`v2.5.0-beta.2`) — Windows (x64) and Linux (x64), osu!standard and osu!catch diffs** (osu!mania diffs can be imported as keysounds). VST3 plugins work on Windows only. macOS is paused; its last build is in [`v2.1.0-beta.1`](https://github.com/YogeGod/dawsu-rs/releases/tag/v2.1.0-beta.1). Test on the built-in practice mapset or a copy of your map first, and [report anything odd](docs/wiki/Reporting-Bugs.md).

---

## Why use it

If you've hitsounded a full spread in osu!, you know the drill: clicking objects one by one with `W`/`E`/`R`, juggling `C1`/`C2` indexes and green lines — or building an 18K mania HS diff, bouncing it through a copier, cleaning up barcoding, and remembering to delete `[Hitsounds]` before nomination.

**dawsu!** puts that whole workflow on one timeline. Every sample gets a lane, every diff plays back live, and nothing touches your mapset until you've heard it and checked the `.osu` diff.

| The usual way | In dawsu! |
| :--- | :--- |
| Click objects one by one for samplesets, additions, and `C1`/`C2` indexes | Draw hits straight onto named sample lanes under your circles and sliders |
| Build an 18K mania HS diff, run a copier, delete `[Hitsounds]` before nomination | Capture one **Shared Base** and see matched, empty, and orphaned hits on every diff |
| Place green lines by hand for section volumes, then clean up barcoding | Draw a volume curve and write clean green lines, keeping `5%` slider-end mutes intact |
| Save and hope, or open the `.osu` in Notepad to see what changed | Listen to every diff and read the exact `.osu` diff before anything is written |

---

## Your maps are safe

<table>
<tr>
<td width="50%" valign="top">
<b>Opening a map never touches it</b><br>
Nothing is written until you save or export.
</td>
<td width="50%" valign="top">
<b>Only your edits change</b><br>
Red lines, objects, and untouched lines stay byte-for-byte identical.
</td>
</tr>
<tr>
<td width="50%" valign="top">
<b>Backups stay out of your mapset</b><br>
Every overwritten <code>.osu</code> is backed up to dawsu!'s app data folder (<code>%LOCALAPPDATA%\dawsu-rs</code> on Windows) first, keeping your Songs folder clean for Mapset Verifier.
</td>
<td width="50%" valign="top">
<b>One-click rollback</b><br>
<b>File → Revert mapset to original…</b> takes the whole mapset back to how it was when you opened it (and <b>Undo revert</b> brings your edits back).
</td>
</tr>
</table>

> [!TIP]
> Want to poke around without risking a real map? Click **Practice mapset** on the start screen for a built-in two-diff sandbox.

---

## Features

### Hitsounding on a timeline

Every sample in your mapset becomes a lane, grouped into **Normal**, **Soft**, and **Drum**. Your circles, sliders, and song waveform sit right above the lanes, so you're always looking at the song and the mapped rhythm together.

<table>
<tr>
<td width="50%" valign="top">
<b>Drawing &amp; timing</b>
<ul>
<li>Draw, erase, mute, grab, or drag smooth fades across a section with <b>Ramp</b> (linear, ease in/out, S-curve) — including direct slider-body editing and a classic <b>Default</b> hitsounding mode.</li>
<li>Snap to the beat grid or directly onto hit objects from <code>1/1</code> to <code>1/16</code>, triplets, or custom divisors like <code>1/5</code> and <code>1/7</code>.</li>
<li>Organize lanes with multi-lane drag-to-reorder and colorable, moveable sample folders.</li>
<li>Arm <b>Tap record</b> and play lanes live with <kbd>A</kbd>–<kbd>;</kbd> (or a MIDI controller) while the song rolls — the whole take undoes in one <kbd>Ctrl</kbd>+<kbd>Z</kbd>.</li>
<li>Click the selection readout in the top bar to copy a modding timestamp like <code>00:42:123 (1,2) -</code>.</li>
</ul>
</td>
<td width="50%" valign="top">
<b>Listening, mixing &amp; audio sync</b>
<ul>
<li>Switch the Volume controller between <b>Per-note</b> bars and a continuous <b>Volume Line</b> curve (snapping to unsnapped objects too), or mute, solo, and balance lanes with live meters in the <b>Mixer</b>.</li>
<li><b>0 ms osu! BASS-matched audio sync</b> for MP3 and Ogg Vorbis tracks, plus ruler looping/skipping and pitch-preserving slowdown down to 25%.</li>
<li>Flip on <b>Skin sounds only</b> to hear how the map feels for players who turn on <i>Ignore beatmap hitsounds</i>.</li>
<li>Press <kbd>F2</kbd> for the <b>Overview</b>: every diff of the spread under the song, with its hitsounds as diamonds and what differs from your main diff. Click a row to unfold it, double-click to edit.</li>
</ul>
</td>
</tr>
</table>

<p align="center">
<img src="docs/screenshots/readme/overview.png" alt="The Mapset Overview of a song: its background and title, a ruler with sections and the waveform, and six difficulties with their hitsounds as colored diamonds. Hollow red ones are missing." width="100%">
<br>
<sub>Mapset Overview (<code>F2</code>): every difficulty with its hitsounds on one timeline. Hollow red diamonds are missing from that difficulty.</sub>
</p>

### Built-in Sample Editor

Open the non-destructive **Sample Editor** from the Mixer channel's **`e`** button, lane right-click, Inspector, or Media Browser without leaving dawsu!.

<p align="center">
<img src="docs/screenshots/sample-editor.png" alt="The dawsu! Sample Editor with left VST3 FX Inserts rack, Cubase-style Channel Strip modules, interactive Parametric EQ tab, and bottom Waveform analyser" width="100%">
<br>
<sub>Sample Editor: independent VST3 FX Inserts on the left, Channel Strip / Parametric EQ / Fades &amp; Trim / Layer B tabs in the center, and the zoomable Waveform analyser at the bottom.</sub>
</p>

- **VST3 FX Inserts & Bounce (Windows):** Load up to 8 independent VST3 effect plugins in the left Inserts rack, open their native plugin windows, adjust wet/dry mix, bypass, reorder, and bake the full VST3 FX chain (with latency compensation and up to +4 s reverb/delay tail capture) directly into **Bounce & Replace lane**, **Bounce to new lane**, or **Save WAV copy**.
- **Channel Strip:** Cubase-style vertical modules for **Pitch & Stretch** (`-24` to `+24` semitones + cents, `0.25×`–`4.0×` time stretch), **Env Shaper** (Attack / Sustain transient designer), **Compressor** (with transfer curve and live Gain Reduction meter), and **Output & Limiter** (Gain, Peak / `-0.3 dBTP` True-Peak Normalize, Safety Limiter).
- **4-Band Parametric EQ:** Dedicated **Equalizer** tab with an interactive log-frequency response curve, 4 draggable numbered band nodes (`1 LO`, `2 LMF`, `3 HMF`, `4 HI` supporting Bell, Low/High Shelf, High/Low Pass, and Notch + scroll-wheel Q), and independent `PRE` 12/24 dB/oct High-Pass and Low-Pass cut filters.
- **Fades & Trim + Layer B + Bottom Waveform:** Dedicated **Fades & Trim** tab (trim, zero-crossing snap, remove leading silence, reverse, DC removal, and Linear/Exp/S-Curve fades), **Layer B** two-sample layering (`-100..+100 ms` offset, polarity invert `Ø`, M/S), and a persistent bottom **Waveform** analyser with A/B audition and osu! Ranking Criteria health checks.

### One set of hitsounds for the whole spread

<table>
<tr>
<td width="54%" valign="middle" align="center">
<img src="docs/screenshots/readme/shared-base.png" alt="The Shared Base layer window, showing matched, empty and orphaned counts for the Hard and Normal difficulties" width="100%">
</td>
<td width="46%" valign="top">
<p>Hitsound one diff (your top diff or a blank <code>[Hitsounds]</code> diff), then capture it as the <b>Shared Base</b>. dawsu! lines it up against the rest of the spread and shows what matched, what's still empty, and which hits have no object to land on.</p>
<p>Need to thin out busy cymbals on Easy and Normal so lowdiffs don't drown in overfeedback? Add a <b>lane rule</b> to mute or swap a lane, or tweak individual hits, without touching the other diffs.</p>
<p>Section volume curves export as green lines only, so shaping verses and choruses won't inflate your <code>.osz</code> with extra <code>.wav</code> files.</p>
</td>
</tr>
</table>

### See what every difficulty gets before you export

<p align="center">
<img src="docs/screenshots/readme/export-review.png" alt="The Export window: every difficulty with how many hits it gets, one of them open with a small timeline of its hits" width="100%">
<br>
<sub>How many hits each difficulty gets, a small timeline of them, and why some don't fit.</sub>
</p>

Hitting **Export…** shows you the whole plan before anything touches disk.

- Every difficulty has a row that says how many hits it gets, with a **Listen** button so you can hear how it actually sounds. Open a row to see each hit on a small timeline, why some don't fit, and the lines of the `.osu` file that change.
- Mute slider ends without a hit with `5%` green lines, and choose whether a file that only holds osu!'s default sounds is written.
- **Trim and fix samples** takes the silence before a sound away (so hits don't chew into tight OD windows) and pads anything under 25 ms, while flagging MP3 hitsounds and sample rates above 48 kHz.
- Before writing, dawsu! reads its own output back to make sure the `.osu` parses cleanly, objects and red lines stayed put, hitsounds round-trip, and every sample exists. If a difficulty looks wrong, export waits until you switch it off.
- Write straight into the `.osu` files of your mapset, into one `.osz` with the whole mapset, or into a separate hitsound-only folder (`16-bit WAV`, `32-bit float WAV`, or `Ogg Vorbis`). Old files are listed first and moved outside your mapset — nothing gets deleted behind your back.

### Keysounds in a piano roll

<table>
<tr>
<td width="50%" align="center" valign="top">
<img src="docs/screenshots/readme/keysounds-roll.png" alt="The Keysounds piano roll aligned under hit objects, with velocity bars underneath and scale controls on the left" width="100%">
<br>
<sub>Piano roll locked to your hit objects, with velocity editing and scale controls.</sub>
</td>
<td width="50%" align="center" valign="top">
<img src="docs/screenshots/readme/keysounds-vst3.jpg" alt="The Keysounds piano roll hosting a live Hive 2 VST3 synth window inside dawsu!" width="100%">
<br>
<sub>Load any VST3 synth (like Hive 2) and audition notes live on the piano roll.</sub>
</td>
</tr>
</table>

Switch to **Keysounds** and the lanes turn into a piano roll aligned to your hit objects.

- Play notes through the built-in `.sf2` / `.sfz` sampler with no extra plugins, or load any VST3 instrument (Windows).
- Draw and edit in the Key Editor: Pencil (<kbd>3</kbd>), Scissor split (<kbd>2</kbd>, <kbd>Alt</kbd>-click repeated cuts), sustained held typing notes (<kbd>Alt</kbd>+<kbd>K</kbd>), live Tap Recording, MIDI controller recording, `.mid` import/export (velocity and sustain pedal CC64 included), or pull keysounds straight out of an osu!mania diff.
- Identical notes merge into shared samples when you bounce (or export straight into Hitsounds lanes), next to a live Bancho `.osz` budget gauge (`5 MB + 10 MB/min`, up to `200 MB` as in osu!lazer) so you don't blow upload size.
- Flags notes 1–2 ms off snap and duplicate chord sounds. Chords on a single osu!standard object flatten into one sample or reduce to the top note — no `.osb` Ghost Feedback (SB-HS) hacks needed.

### Drum kits

Switch to **Drums** if you'd rather see *Kick*, *Snare*, and *Crash* than raw sample filenames.

- Pick from 11 built-in drum maps (including the default osu! kit and Net0 hitsound kit), or import `.drm`, `.nka`, and `.dawsudrum` maps.
- Load a VST3 drum plugin, play it live on your lanes, then bounce velocity tiers into osu!-ready samples.
- Click **+ Stem** to split the drums out of the song locally on your CPU (downloads a ~287 MB SHA-256-verified model once; nothing leaves your PC), then press <kbd>T</kbd> to flip between the song and isolated drums.

<table>
<tr>
<td width="50%" align="center" valign="top">
<img src="docs/screenshots/readme/drum-map-setup.png" alt="Drum Map Setup dialog mapping MIDI notes to named drum instruments, samples, osu! lanes, and colors" width="100%">
<br>
<sub><b>Drum Map Setup:</b> map MIDI pitches to named kit pieces, osu! lanes, and reusable sample presets.</sub>
</td>
<td width="50%" align="center" valign="top">
<img src="docs/screenshots/readme/make-hitsound-pack.jpg" alt="Make hitsound pack from kit dialog with per-instrument waveform preview, gain, normalization, trim, and fades" width="100%">
<br>
<sub><b>Make hitsound pack:</b> preview, normalize, trim, and fade each drum piece before bouncing a pack.</sub>
</td>
</tr>
</table>

<p align="center">
<img src="docs/screenshots/readme/drum-sound-defaults.png" alt="Drum sound defaults dialog choosing which osu! hitsound each drum family uses automatically" width="85%">
<br>
<sub><b>Drum sound defaults:</b> pick which osu! hitsound each drum family uses when rebuilding or creating drum maps.</sub>
</p>

> [!IMPORTANT]
> **dawsu! never places hits for you.** The drum stem only helps you hear buried percussion — every hit in your map is still placed by hand. The osu! Ranking Criteria forbid automated hitsound placement, and dawsu! respects that line.

### Works with osu!

- **Open from osu!** grabs whatever map you have open in the osu!stable editor (including Mapping Tools IPC), or the one you sent out of osu!lazer with **Edit externally**.
- Keep editing in osu! alongside dawsu! without losing work: dawsu! reloads when you have no unsaved edits, and asks which version to keep when you do. **Keep my edits** puts your unsaved hits on the version you saved in osu!.
- After a save, dawsu! can reload the osu!stable editor for you (<kbd>Ctrl</kbd>+<kbd>L</kbd>).
- Pick osu! editor controls or DAW-style shortcuts, rebind whatever you like, and press <kbd>Ctrl</kbd>+<kbd>K</kbd> to jump to any command.

---

## Install

<p align="center">
<img src="docs/screenshots/readme/start-screen.png" alt="The dawsu! start screen on a real Songs folder: ranked mapsets with their hitsounds on one timeline, and Gourmet Race unfolded into its nine difficulties" width="100%">
<br>
<sub>The start screen lists your songs with their hitsounds. Setup walks you through audio output, your Songs folder, shortcuts, and your first map.</sub>
</p>

Grab the latest **Windows** or **Linux** build from the [**Releases page**](https://github.com/YogeGod/dawsu-rs/releases). The macOS files below are from the older [`v2.1.0-beta.1`](https://github.com/YogeGod/dawsu-rs/releases/tag/v2.1.0-beta.1) release. Third-party VST3 plugins work on Windows only:

| Platform / Package | File | Best for |
| :--- | :--- | :--- |
| **Windows Setup installer** *(recommended)* | `*-windows-x64-setup.exe` | Most Windows mappers — per-user install, optional desktop shortcut and `.osu`/`.osz` associations |
| **Windows Portable ZIP** | `*-windows-x64-portable.zip` | Unzip anywhere and run `dawsu.exe` with no install |
| **macOS `.app` bundle** *(ARM64 & Intel, 2.1 only)* | `*-macos-arm64.tar.gz`, `*-macos-x64.tar.gz` | Extract `dawsu!.app` into `/Applications` |
| **Linux bundle** *(x64)* | `*-linux-x64.tar.gz` | Ubuntu 22.04, Debian 12, Fedora 36 or newer. Extract it and run `dawsu-install.sh`, then open dawsu! from your app menu |

1. **Run it.** Beta builds aren't code-signed yet — check `SHA256SUMS.txt` on the Releases page if you want to verify the download first. On Windows SmartScreen, click **More info → Run anyway**; on macOS Gatekeeper, allow it in **System Settings → Privacy & Security** (or clear quarantine with `xattr -cr dawsu!.app`).
2. **Work through Setup.** Pick your audio output, osu! Songs folder, and shortcut style at the bottom of the start screen.
3. **Open a map.** Click **Practice mapset** to get a feel for the timeline, or open one of your own maps to edit a diff directly or start a blank `[Hitsounds]` diff.

---

## Guides

| Guide | What it covers |
| :--- | :--- |
| [**Setting Up**](docs/wiki/Setting-Up.md) | Installing, audio output, Songs folder, shortcuts, and connecting with osu! |
| [**First Project**](docs/wiki/First-Project.md) | The timeline, placing and tapping hits, volumes, skin safety, and saving |
| [**Shared Base & Export**](docs/wiki/Shared-Base-and-Export.md) | Spreading hitsounds across diffs, lane rules, green-line volumes, and Export |
| [**Project Files**](docs/wiki/Project-Files.md) | Keeping a whole project in one `.dawsuhs` file, moving it, and exporting it to osu! |
| [**Drums, Stems & Keysounds**](docs/wiki/Drums-Stems-and-Keysounds.md) | Drum maps, VST3 kits, drum stems, the piano roll, and MIDI |
| [**FAQ**](docs/wiki/FAQ.md) | File safety, backups, osu!stable and osu!lazer, Ranking Criteria, updates |
| [**Reporting Bugs**](docs/wiki/Reporting-Bugs.md) | Where crash logs live and what makes a useful bug report |

---

## Looking for something simpler?

If you want a lighter, more stripped-back hitsound editor without the extra DAW side of things (VST3 plugins, live recording, drum-kit bounce, or full mixing tools), check out [**hitsounds-rs**](https://github.com/SEApodEErman/hitsounds-rs).

It keeps the workflow focused on straightforward hitsounding for **osu!stable** (both standard and **osu!catch**): a simple channel grid with one base layer and per-diff overrides, optional local drum-stem playback, Mapping Tools-style sample merging and green lines, read-back checks, and automatic backups — without the full DAW learning curve.

dawsu!'s volume curves, its Shared Base lane rules and parts of its Export are adapted from hitsounds-rs. Thank you, SEApodEErman! See [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

---

## Privacy, updates & feedback

<table>
<tr>
<td width="33%" valign="top">
<b>No accounts, no telemetry</b><br>
Only goes online to check GitHub Releases for updates and, if you ask for drum stems or a free SoundFont, download it once. See <a href="PRIVACY.md">PRIVACY.md</a>.
</td>
<td width="33%" valign="top">
<b>Verified updates</b><br>
In-app updates are checked against <code>SHA256SUMS.txt</code> before installing. See <a href="CHANGELOG.md">CHANGELOG.md</a> for what changed.
</td>
<td width="34%" valign="top">
<b>Feedback &amp; bugs</b><br>
Something broke, or doesn't fit how you hitsound? <a href="https://github.com/YogeGod/dawsu-rs/issues">Open an issue</a> — crash log paths are in <a href="docs/wiki/Reporting-Bugs.md">Reporting Bugs</a>.
</td>
</tr>
</table>

---

## License & credits

- **Code:** [GPL-3.0-or-later](LICENSE).
- **Default osu! sounds:** Standard builds bundle osu!'s 21 default hit and slider sounds unchanged from `ppy/osu-resources` under **CC BY-NC 4.0**, kept apart in [assets/osu-defaults-cc-by-nc/](assets/osu-defaults-cc-by-nc/) with their own [LICENSE.txt](assets/osu-defaults-cc-by-nc/LICENSE.txt). Builds that include them must not be sold.
- **Third-party notices:** Listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

<details>
<summary><b>Building from source</b></summary>

<br>

Windows, macOS, and Linux are supported. You need [Rust](https://rustup.rs) (the pinned toolchain installs itself via `rust-toolchain.toml`), a C/C++ toolchain (MSVC on Windows, Xcode CLT on macOS, `gcc`/`pkg-config` + ALSA/GTK dev libs on Linux), and LLVM for `libclang`.

```bash
cargo run -p dawsu-native --release --locked
```

Add `--no-default-features` to build without the CC BY-NC default sounds and the drum-stem feature. VST3 hosting (Windows only) also needs the helper in `native/vst3-host`, built with CMake and the Steinberg VST 3 SDK.

</details>

<br>

<p align="center">
<sub>dawsu! is a community tool — not affiliated with or endorsed by ppy Pty Ltd.</sub>
</p>
