<div align="center">

<img src="docs/screenshots/readme/logo.png" alt="dawsu! logo" width="96" height="96">

<h1>dawsu!</h1>

<p><b>A hitsound and keysound editor for osu! mappers.</b></p>

<p>
Your samples become lanes under the song waveform. Draw hits on them, carry the arrangement across every diff, and review every <code>.osu</code> change before anything is saved.
</p>

<p>
<a href="https://github.com/YogeGod/dawsu-rs/releases"><img alt="Latest release" src="https://img.shields.io/github/v/release/YogeGod/dawsu-rs?include_prereleases&amp;label=download&amp;style=flat-square&amp;logo=github&amp;logoColor=ffffff&amp;color=ff66aa&amp;labelColor=1b1b1e"></a>
<a href="#install"><img alt="Windows 10 and 11, 64-bit" src="https://img.shields.io/badge/Windows-10%20%7C%2011%20(x64)-4fc3f7?style=flat-square&amp;labelColor=1b1b1e"></a>
<a href="#works-with-osu"><img alt="For osu!stable and osu!lazer" src="https://img.shields.io/badge/osu!-stable%20%2B%20lazer-ff66aa?style=flat-square&amp;logo=osu&amp;logoColor=ffffff&amp;labelColor=1b1b1e"></a>
<a href="LICENSE"><img alt="License: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-4fc3f7?style=flat-square&amp;labelColor=1b1b1e"></a>
</p>

<p>
<a href="https://github.com/YogeGod/dawsu-rs/releases"><b>Download</b></a> &nbsp;·&nbsp;
<a href="docs/wiki/First-Project.md">First project</a> &nbsp;·&nbsp;
<a href="docs/wiki/FAQ.md">FAQ</a> &nbsp;·&nbsp;
<a href="CHANGELOG.md">Changelog</a> &nbsp;·&nbsp;
<a href="docs/wiki/Reporting-Bugs.md">Report a bug</a>
</p>

<br>

<img src="docs/screenshots/timeline-editor.png" alt="The dawsu! timeline: hit objects over the song waveform, with one lane per hitsound sample and a volume lane underneath" width="100%">

<sub>Hit objects over the song waveform, grouped sample lanes in the middle, and a volume / mixer lane underneath.</sub>

</div>

<br>

> [!NOTE]
> **Early alpha — Windows 10/11 (x64), osu!standard diffs** (osu!mania diffs can be imported as keysounds; macOS and Linux are planned). Expect rough edges, test on the built-in practice mapset or a copy of your map first, and [report anything odd](docs/wiki/Reporting-Bugs.md).

---

## Why use it

Hitsounding in osu! usually means juggling samplesets, additions, custom indexes, and green lines one object at a time — or splitting the job across a separate hitsound diff, a copier tool, and a DAW. **dawsu!** brings the whole workflow into one timeline: one lane per sample, live playback for every diff, non-destructive spread copying, and verified `.osu` exports.

| Traditional workflow | In dawsu! |
| :--- | :--- |
| Pick samplesets, additions, and custom indexes per object | **Draw hits on named sample lanes**, right under the beatmap objects |
| Maintain a hitsound diff and re-run a copier after every tweak | **Share one base across the spread** with per-diff rules and live match counts |
| Add green lines by hand (or bounce duplicate files) for volumes | **Draw a volume curve** and let dawsu! write green lines only |
| Save blindly or open `.osu` files in a text editor to verify | **Audition each diff and read the `.osu` diff** before anything touches disk |

---

## Your maps are safe

<table>
<tr>
<td width="50%" valign="top">
<b>Read-only on open</b><br>
Opening a mapset never modifies it. Nothing is written to disk until you save or export.
</td>
<td width="50%" valign="top">
<b>Byte-identical saves</b><br>
Saving rewrites only the lines you edited. Everything else in the <code>.osu</code> stays byte-for-byte the same.
</td>
</tr>
<tr>
<td width="50%" valign="top">
<b>External backups</b><br>
Every changed file is backed up to <code>%LOCALAPPDATA%\dawsu-rs</code> first — outside your Songs folder, keeping the mapset clean.
</td>
<td width="50%" valign="top">
<b>Full mapset rollback</b><br>
Restore every <code>.osu</code> to its original state anytime via <b>File → Revert mapset to original…</b> (with <b>Undo revert</b>).
</td>
</tr>
</table>

> [!TIP]
> Want to try the editor without touching a real map? Click **Try practice mapset** on the Start screen to open a built-in two-diff sandbox.

---

## Features

### Hitsounding on a timeline

Every sample in the mapset gets its own lane, grouped by **Normal**, **Soft**, and **Drum** set. Circles and sliders sit on the waveform above the lanes so you always see what you're hitsounding.

<table>
<tr>
<td width="50%" valign="top">
<b>Editing &amp; timing</b>
<ul>
<li><b>Tools &amp; curves</b> — Draw, erase, mute, grab, and edit ranges, or drag fades with the <b>Ramp</b> tool (linear, ease in/out, S-curve).</li>
<li><b>Flexible snapping</b> — Snap to the beat grid or hit objects from <code>1/1</code> to <code>1/16</code>, or type custom divisors like <code>1/5</code> or <code>1/7</code>.</li>
<li><b>Live tap recording</b> — Arm <b>Tap record</b> and tap hits with <kbd>A</kbd>–<kbd>L</kbd> (or Numpad <code>1</code>–<code>9</code>) while the song plays; the whole take undoes in one step.</li>
<li><b>Modding timestamps</b> — Click the selection readout in the top bar to copy timestamps like <code>00:42:123 (1,2) -</code>.</li>
</ul>
</td>
<td width="50%" valign="top">
<b>Playback, mixing &amp; overview</b>
<ul>
<li><b>Volume &amp; Mixer</b> — Drag bars in the <b>Volume</b> lane for per-hit loudness, and mute, solo, or balance lanes with live meters in the <b>Mixer</b>.</li>
<li><b>Practice playback</b> — Loop any section and slow playback down to 25% without changing the pitch.</li>
<li><b>Skin sounds only</b> — Hear the map the way players who ignore beatmap hitsounds will.</li>
<li><b>Mapset Overview (<kbd>F2</kbd>)</b> — See every diff under the song colored by star rating, audition any diff, and double-click to open it.</li>
</ul>
</td>
</tr>
</table>

### One set of hitsounds for the whole spread

<table>
<tr>
<td width="54%" valign="middle" align="center">
<img src="docs/screenshots/readme/shared-base.png" alt="The Shared Base layer window, showing matched, empty and orphaned counts for the Hard and Normal difficulties" width="100%">
</td>
<td width="46%" valign="top">
<p>Hitsound one diff, then capture it as the <b>Shared Base</b>. dawsu! projects it onto every other diff and shows how many hits matched, how many objects were left empty, and how many hits had no object to land on.</p>
<ul>
<li><b>Lane rules</b> — Adjust a single diff without touching the others: mute or swap a lane, or add and remove individual hits across the whole diff or just one section.</li>
<li><b>Green-line volume curves</b> — Export section volume changes as green lines only, avoiding duplicated sample files and <code>.osz</code> bloat.</li>
</ul>
</td>
</tr>
</table>

### A review before every export

<p align="center">
<img src="docs/screenshots/readme/export-review.png" alt="The Export review window, with a coverage bar, a Listen button, the .osu diff count and a passed read-back check" width="100%">
<br>
<sub>Per-diff match coverage, instant auditioning, line-by-line <code>.osu</code> diffs, and pre-write verification.</sub>
</p>

- **Per-diff preview** — Every target diff shows a coverage bar, a **Listen** button to audition the result, and a section-by-section `.osu` diff.
- **Pre-write read-back check** — Before writing, dawsu! reads its own output back to verify the `.osu` parses cleanly, hit objects and red lines are untouched, hitsounds and volumes round-trip, and every referenced sample exists. Any failure blocks the export.
- **Auto-fix & linting** — **Auto-fix samples** trims leading silence and pads samples shorter than 25 ms for osu! compatibility; dawsu! also flags MP3 hitsounds and sample rates above 48 kHz.
- **Flexible output** — Export straight into the mapset or into a standalone hitsound-only folder, as 16-bit WAV, 32-bit float WAV, or Ogg Vorbis.
- **Safe cleanup** — Unused sample files are listed first and archived to a folder outside the mapset rather than deleted.

### Keysounds in a piano roll

<p align="center">
<img src="docs/screenshots/keysounds.png" alt="The Keysounding piano roll, with a melody track over the hit objects and a velocity lane underneath" width="100%">
<br>
<sub>Inline piano roll aligned to your hit objects, with velocity editing underneath.</sub>
</p>

- **Built-in sampler + VST3** — Play notes with the built-in `.sf2` / `.sfz` sampler or any VST3 instrument.
- **Play, record, or import** — Click notes in, play on your computer keyboard (<kbd>Alt</kbd>+<kbd>K</kbd>), record a MIDI keyboard, import/export `.mid`, or pull keysounds out of an osu!mania diff.
- **Smart deduplication** — Identical notes merge into shared samples on bounce, tracked by a live `.osz` 10 MB budget gauge.
- **Chord handling** — Flatten chords landing on a single object into one polyphonic sample or reduce them to the top note (no `.osb` storyboard needed).

### Drum kits

Switch to **Drums** to work with drum names instead of raw sample filenames.

- **Built-in & imported maps** — Start from 11 built-in drum maps (including the default osu! kit and Net0 hitsound kit), or import `.drm`, `.nka`, or `.dawsudrum` maps.
- **Live VST3 kits** — Load a VST3 drum plugin, play it live on your lanes, then bounce the kit into osu!-ready hitsound samples.
- **Local drum stems** — Click **+ Stem** to separate the drums from the song on your CPU (downloads a ~287 MB SHA-256-verified model once on first use; nothing is uploaded), then press <kbd>T</kbd> to switch between the song and isolated drums.

> [!IMPORTANT]
> **dawsu! never places hits for you.** The drum stem is only a listening aid — every hit in your map is one you placed yourself. That's deliberate: the osu! Ranking Criteria forbid automated hitsound placement.

### Works with osu!

- **Open from osu!** — Picks up the map open in the osu!stable editor, or the one sent out of osu!lazer via **Edit externally**.
- **External-edit protection** — Saving in osu! while the same diff is open in dawsu! won't clobber your work: dawsu! auto-reloads when clean, and asks which version to keep when you have unsaved edits.
- **Auto-reload in osu!stable** — After saving, dawsu! can reload the osu!stable editor for you.
- **Your shortcuts** — Start with osu! editor or DAW-style bindings, rebind anything, and press <kbd>Ctrl</kbd>+<kbd>K</kbd> to search every command.

---

## Install

<p align="center">
<img src="docs/screenshots/readme/start-screen.png" alt="The dawsu! Start screen, with cards to open a map, start a new hitsound difficulty, open from osu! or try the practice mapset" width="100%">
<br>
<sub>The Start screen and Ready checklist walk you through audio output, Songs folder, shortcuts, and your first map.</sub>
</p>

Download a Windows (x64) build from the [**Releases page**](https://github.com/YogeGod/dawsu-rs/releases):

| Package | File | Best for |
| :--- | :--- | :--- |
| **Setup installer** *(recommended)* | `*-windows-x64-setup.exe` | Most users — per-user install, optional desktop shortcut and `.osu`/`.osz` associations |
| **Portable ZIP** | `*-windows-x64-portable.zip` | Unzip anywhere and run `dawsu.exe` with no install |

1. **Run it.** Alpha builds aren't code-signed yet, so Windows SmartScreen may warn you — verify the checksum against `SHA256SUMS.txt` on the Releases page if you'd like, then click **More info → Run anyway**.
2. **Complete the Ready bar.** Pick your audio output, osu! Songs folder, and shortcut style on the Start screen.
3. **Open a map.** Click **Try practice mapset** to test drive the editor, or open one of your own maps to edit a diff directly or start a blank `[Hitsounds]` diff.

---

## Guides

| Guide | What it covers |
| :--- | :--- |
| [**Setting Up**](docs/wiki/Setting-Up.md) | Installing, audio output, Songs folder, shortcuts, and connecting with osu! |
| [**First Project**](docs/wiki/First-Project.md) | The timeline, placing and tapping hits, volumes, and saving |
| [**Shared Base & Export**](docs/wiki/Shared-Base-and-Export.md) | Sharing hitsounds across diffs, lane rules, volume curves, and the Export review |
| [**Drums, Stems & Keysounds**](docs/wiki/Drums-Stems-and-Keysounds.md) | Drum maps, VST3 kits, drum stems, the piano roll, and MIDI |
| [**FAQ**](docs/wiki/FAQ.md) | File safety, backups, osu!stable and osu!lazer, updates |
| [**Reporting Bugs**](docs/wiki/Reporting-Bugs.md) | Where crash logs live and what makes a useful report |

---

## Privacy, updates & feedback

<table>
<tr>
<td width="33%" valign="top">
<b>No accounts, no telemetry</b><br>
Only connects online to check GitHub Releases for updates and, if requested, download the local stem model once. See <a href="PRIVACY.md">PRIVACY.md</a>.
</td>
<td width="33%" valign="top">
<b>Verified updates</b><br>
In-app updates are always checked against <code>SHA256SUMS.txt</code> before installing. See <a href="CHANGELOG.md">CHANGELOG.md</a> for what's new.
</td>
<td width="34%" valign="top">
<b>Feedback &amp; bugs</b><br>
If something breaks or doesn't fit how you hitsound, <a href="https://github.com/YogeGod/dawsu-rs/issues">open an issue</a> (crash log paths are in <a href="docs/wiki/Reporting-Bugs.md">Reporting Bugs</a>).
</td>
</tr>
</table>

---

## License & credits

- **Code:** [GPL-3.0-or-later](LICENSE).
- **Default osu! sounds:** Standard builds bundle osu!'s 21 default hit and slider sounds unchanged from `ppy/osu-resources` under **CC BY-NC 4.0**, kept separate in [assets/osu-defaults-cc-by-nc/](assets/osu-defaults-cc-by-nc/) with their own [LICENSE.txt](assets/osu-defaults-cc-by-nc/LICENSE.txt). Builds that include them must not be sold.
- **Third-party notices:** Listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

<details>
<summary><b>Building from source</b></summary>

<br>

Windows is the supported target right now. You need [Rust](https://rustup.rs) (the pinned toolchain installs itself via `rust-toolchain.toml`), the MSVC C++ build tools, and LLVM for `libclang`.

```powershell
cargo run -p dawsu-native --release --locked
```

Add `--no-default-features` to build without the CC BY-NC default sounds and the drum-stem feature. VST3 hosting also needs the helper in `native/vst3-host`, built with CMake and the Steinberg VST 3 SDK.

</details>

<br>

<p align="center">
<sub>dawsu! is a community tool — not affiliated with or endorsed by ppy Pty Ltd.</sub>
</p>
