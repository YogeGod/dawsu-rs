<div align="center">

<img src="docs/screenshots/readme/logo.png" alt="dawsu! logo" width="96" height="96">

<h1>dawsu!</h1>

<p><b>Hitsound your mapset like you'd mix a song.</b></p>

<p>
Every sample in your mapset becomes a lane under the song waveform and your hit objects.<br>
Draw your hitsounds once, copy them to every diff, and check the result before a single file is written.
</p>

<p>
<a href="https://github.com/YogeGod/dawsu-rs/releases"><img alt="Latest release" src="https://img.shields.io/github/v/release/YogeGod/dawsu-rs?include_prereleases&amp;label=download&amp;color=ff66aa&amp;labelColor=1b1b1e"></a>
<img alt="Windows 10 and 11, 64-bit" src="https://img.shields.io/badge/Windows-10%20%7C%2011%20(x64)-4fc3f7?labelColor=1b1b1e">
<img alt="For osu!stable and osu!lazer" src="https://img.shields.io/badge/osu!-stable%20%2B%20lazer-ff66aa?labelColor=1b1b1e">
<a href="LICENSE"><img alt="Licence: GPL-3.0-or-later" src="https://img.shields.io/badge/licence-GPL--3.0--or--later-4fc3f7?labelColor=1b1b1e"></a>
</p>

<p>
<a href="https://github.com/YogeGod/dawsu-rs/releases"><b>Download</b></a> ·
<a href="docs/wiki/First-Project.md">First project</a> ·
<a href="docs/wiki/FAQ.md">FAQ</a> ·
<a href="docs/wiki/Reporting-Bugs.md">Report a bug</a>
</p>

<img src="docs/screenshots/timeline-editor.png" alt="The dawsu! timeline: hit objects over the song waveform, with one lane per hitsound sample and a volume lane underneath" width="100%">

</div>

> **v1.8.0-alpha.2** — Alpha for Windows 10/11 (x64). Things will change and some will break, so [bug reports](docs/wiki/Reporting-Bugs.md) are very welcome.

## Why it exists

Hitsounding in the osu! editor means clicking objects one at a time and keeping sample sets, additions, custom indexes and green lines in your head. dawsu! lays the same information out the way a DAW would.

| In the osu! editor | In dawsu! |
| --- | --- |
| Set the sample set and additions object by object | Draw hits on a lane named after the sample it plays |
| Keep a hitsound diff and copy it over with a separate tool | Copy to every diff from one window, with matched and unmatched counts per diff |
| Change section volume by adding and editing green lines by hand | Draw a volume curve and dawsu! writes the green lines |
| Find out what a save changed by diffing the `.osu` yourself | Read the line-by-line `.osu` diff and listen to the result before you export |

## Your maps stay safe

- **Opening a mapset never edits it.** Nothing is written until you press Save or Export.
- **Lines you didn't touch stay byte-identical.** Save changes only the lines your hitsound edits need.
- **Backups live outside your Songs folder**, in `%LOCALAPPDATA%\dawsu-rs`, so your mapset folder stays clean for ranking.
- **You can undo the whole mapset.** **File → Revert mapset to original…** restores every `.osu` to how dawsu! first found it.
- **There is a sandbox.** **Try practice mapset** opens a built-in 2-diff set that never touches your real maps.

## What you can do

### Draw hitsounds on lanes

Each sample file is a lane, grouped under Normal set, Soft set and Drum set, with your circles and sliders shown over the waveform above.

- **Seven tools:** Select, Draw, Erase, Mute, Grab, Range and Ramp.
- **Snap** to the beat grid or straight onto hit objects, from `1/1` to `1/16` or a custom divisor you type in.
- **Tap hits in live** while the song plays, using <kbd>A</kbd>–<kbd>L</kbd> or <kbd>Numpad 1</kbd>–<kbd>9</kbd>. The whole take is one undo step.
- **Shape volume** by dragging bars in the Volume lane, or sweep a ramp across a section (linear, ease in, ease out or S-curve).
- **Balance lanes in the Mixer** with mute, solo, faders and meters.
- **Slow the song down** to 25% (or speed it up to 150%) with the pitch kept the same.

### Hitsound one diff, share it with the whole spread

<p align="center">
<img src="docs/screenshots/readme/shared-base.png" alt="The Shared Base layer window, showing matched, empty and orphaned counts for the Hard and Normal difficulties" width="600">
</p>

Capture one difficulty as the **Shared Base** and project it onto the others.

- **See how well it fits each diff** as live `matched`, `empty` and `orphaned` counts.
- **Adjust a single diff without touching the rest.** Lane rules can mute or replace a lane, or add and remove single hits, for one difficulty or one time range.
- **Shape section volume with green lines only.** The volume curve creates no extra sample files.

### Check everything before it is written

<p align="center">
<img src="docs/screenshots/readme/export-review.png" alt="The Export review window, with a coverage bar, a Listen button, the .osu diff count and a passed read-back check" width="100%">
</p>

**Export…** shows you what will happen to each difficulty first.

- **Listen** to how a diff will sound before writing anything.
- **Read the exact `.osu` changes** as a line-by-line diff, with a coverage bar showing which moments matched.
- **A read-back check guards the write.** dawsu! reads its own output back and refuses to export if the `.osu`, the objects and red lines, the hitsounds and volumes, or the sample files don't hold up.
- **Auto-fix samples** trims leading silence and pads samples shorter than 25 ms, to help with the Ranking Criteria.
- **Export into the mapset or into a separate hitsound-only folder**, as 16-bit WAV, 32-bit float WAV or OGG Vorbis.
- **Clean up afterwards.** The unused-files dry-run lists stale sample files before anything is removed.

### Compose keysounds in a piano roll

<p align="center">
<img src="docs/screenshots/keysounds.png" alt="The Keysounding piano roll, with a melody track over the hit objects and a velocity lane underneath" width="100%">
</p>

- **Play instruments without extra plugins** using the built-in `.sf2` and `.sfz` sampler, or host your own VST3 instruments.
- **Get notes in your way:** click them in, type them on your keyboard (<kbd>Alt</kbd>+<kbd>K</kbd>), record a MIDI keyboard, import a `.mid`, or import keysounds from an osu!mania difficulty.
- **Bounce with deduplication.** Identical notes share one sample, and a size gauge shows how big the `.osz` is getting.
- **Resolve chords** that land on a single osu!standard object by flattening them into one sample or keeping the top note.

### Build drum kits

- **Work in drum rows** instead of file names, starting from 11 built-in drum maps or an imported Cubase `.drm`.
- **Host a drum VST3**, play it live on your lanes, then bounce the kit into osu!-ready samples with velocity tiers.
- **Hear buried drums** with **+ Stem**, which separates the drums on your own CPU. <kbd>T</kbd> flips between the song and the drums. Nothing is uploaded.

> [!IMPORTANT]
> **dawsu! never places hits for you.** The drum stem is a listening aid only. Every hit in your map is one you put there, in line with osu!'s rules on automated hitsound placement.

### Work alongside osu!

- **Open from osu!** loads the map you have open in the osu!stable editor, or the one you sent out with **Edit externally** in osu!lazer.
- **Saving in osu! while dawsu! is open is safe.** dawsu! reloads when it has no unsaved edits, and asks you which version to keep when it does.
- **Reload the osu!stable editor after you save**, so it picks up your new hitsounds straight away.
- **Pick your controls:** osu! editor shortcuts or DAW-like keys, all rebindable. <kbd>Ctrl</kbd>+<kbd>K</kbd> searches every command.

## Get started

<p align="center">
<img src="docs/screenshots/readme/start-screen.png" alt="The dawsu! Start screen, with cards to open a map, start a new hitsound difficulty, open from osu! or try the practice mapset" width="100%">
</p>

1. **Download** the Setup installer or the Portable ZIP from the [Releases page](https://github.com/YogeGod/dawsu-rs/releases).
2. **Run it.** Alpha builds are not code-signed yet, so Windows SmartScreen may warn you: click **More info → Run anyway**. You can check the file against `SHA256SUMS.txt` on the same page first.
3. **Tick off the Ready bar** on the Start screen: audio output, your osu! Songs folder, and your shortcut style.
4. **Click Try practice mapset** to learn the editor on a sandbox. Then open one of your own maps and either edit a difficulty directly or start a blank `[Hitsounds]` diff.

## Guides

| Guide | What it covers |
| --- | --- |
| [Setting Up](docs/wiki/Setting-Up.md) | Installing, audio output, Songs folder, shortcuts and connecting with osu! |
| [First Project](docs/wiki/First-Project.md) | The timeline, placing and tapping hits, volumes and saving |
| [Shared Base & Export](docs/wiki/Shared-Base-and-Export.md) | Sharing hitsounds across diffs, lane rules, volume curves and the Export review |
| [Drums, Stems & Keysounds](docs/wiki/Drums-Stems-and-Keysounds.md) | Drum maps, VST3 kits, drum stems, the piano roll and MIDI |
| [FAQ](docs/wiki/FAQ.md) | File safety, backups, osu!stable and osu!lazer, updates |
| [Reporting Bugs](docs/wiki/Reporting-Bugs.md) | Where the crash logs are and what makes a useful report |

## Good to know

- **It is an alpha.** Try it on the practice mapset or a copy of a map before you trust it with a set you are about to submit.
- **osu!standard only for now.** Editing targets osu!standard difficulties. osu!mania is supported as a source for importing keysounds.
- **Windows only for now.** macOS and Linux are planned.
- **It works offline.** There are no accounts and no telemetry. dawsu! only goes online to check GitHub for updates and, if you ask for drum stems, to download the separation model once. Details are in [PRIVACY.md](PRIVACY.md).
- **Updates are verified.** Each download is checked against `SHA256SUMS.txt` before it is installed.

## Feedback

Found a bug, or is something awkward for how you hitsound? [Open an issue](https://github.com/YogeGod/dawsu-rs/issues). The [Reporting Bugs](docs/wiki/Reporting-Bugs.md) guide shows where the crash logs are.

## Licence and credits

- **Code:** [GPL-3.0-or-later](LICENSE).
- **Default osu! sounds:** standard builds include osu!'s 21 default hit and slider sounds, unchanged from `ppy/osu-resources`, under **CC BY-NC 4.0**. They are kept apart in [assets/osu-defaults-cc-by-nc/](assets/osu-defaults-cc-by-nc/) with their own [LICENSE.txt](assets/osu-defaults-cc-by-nc/LICENSE.txt), and a build that includes them must not be sold.
- **Everything else:** see [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

dawsu! is a community tool and is not affiliated with or endorsed by ppy Pty Ltd.

<details>
<summary><b>Building from source</b></summary>

<br>

You need [Rust](https://rustup.rs) (the pinned version installs itself), the MSVC C++ build tools, and LLVM for `libclang`.

```powershell
cargo run -p dawsu-native --release --locked
```

Add `--no-default-features` to build without the CC BY-NC default sounds and the drum-stem feature. VST3 hosting also needs the helper in `native/vst3-host`, built with CMake and the Steinberg VST 3 SDK.

</details>
