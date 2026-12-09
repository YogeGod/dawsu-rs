<div align="center">

<img src="docs/screenshots/readme/logo.png" alt="dawsu! logo" width="96" height="96">

<h1>dawsu!</h1>

<p><b>A hitsound and keysound editor for osu! mappers.</b></p>

<p>
Your samples become lanes under the song. Draw hits on them, copy the result to every diff,<br>
and see exactly what will change before anything is saved.
</p>

<p>
<a href="https://github.com/YogeGod/dawsu-rs/releases"><img alt="Latest release" src="https://img.shields.io/github/v/release/YogeGod/dawsu-rs?include_prereleases&amp;label=download&amp;color=ff66aa&amp;labelColor=1b1b1e"></a>
<img alt="Windows 10 and 11, 64-bit" src="https://img.shields.io/badge/Windows-10%20%7C%2011%20(x64)-4fc3f7?labelColor=1b1b1e">
<img alt="For osu!stable and osu!lazer" src="https://img.shields.io/badge/osu!-stable%20%2B%20lazer-ff66aa?labelColor=1b1b1e">
<a href="LICENSE"><img alt="License: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-4fc3f7?labelColor=1b1b1e"></a>
</p>

<p>
<a href="https://github.com/YogeGod/dawsu-rs/releases"><b>Download</b></a> ·
<a href="docs/wiki/First-Project.md">First project</a> ·
<a href="docs/wiki/FAQ.md">FAQ</a> ·
<a href="docs/wiki/Reporting-Bugs.md">Report a bug</a>
</p>

<img src="docs/screenshots/timeline-editor.png" alt="The dawsu! timeline: hit objects over the song waveform, with one lane per hitsound sample and a volume lane underneath" width="100%">

</div>

> **v1.8.0-alpha.2** — Alpha for Windows 10/11 (x64). It's early, so expect rough edges, and please [report anything odd](docs/wiki/Reporting-Bugs.md).

## Why use it

In the osu! editor, hitsounding means clicking objects one by one while keeping track of samplesets, additions, custom sample indexes and green lines. dawsu! shows the same thing as a timeline, the way a DAW shows a drum track: one lane per sample, and a hit wherever that sample plays.

| In the osu! editor | In dawsu! |
| --- | --- |
| Pick a sampleset and additions for each object | Draw hits on a lane that's named after its sample |
| Keep a hitsound diff and run a copier to spread it | Copy to the whole spread from one window, and see how many hits matched on each diff |
| Add green lines by hand to change the volume | Draw a volume curve and let dawsu! write the green lines |
| Open the `.osu` in a text editor to see what a save changed | Read the `.osu` diff and listen to each diff before you export |

## Your maps are safe

- Opening a mapset doesn't change it. Nothing is written until you save or export.
- Saving only rewrites the lines you edited. Everything else in the `.osu` stays byte-for-byte the same.
- Every file is backed up before it's overwritten. Backups go in `%LOCALAPPDATA%\dawsu-rs`, not your Songs folder, so the mapset folder stays clean.
- You can roll a whole mapset back with **File → Revert mapset to original…**, which restores every `.osu` to how it was when you first opened it.
- If you'd rather not touch a real map yet, **Try practice mapset** on the Start screen opens a built-in two-diff sandbox.

## Features

### Hitsounding on a timeline

Every sample in the mapset gets a lane, grouped by Normal, Soft and Drum set. Your circles and sliders sit on the waveform above the lanes, so you can always see what you're hitsounding.

- There are seven tools: Select, Draw, Erase, Mute, Grab, Range and Ramp.
- Hits snap to the beat grid or directly to hit objects, at any divisor from `1/1` to `1/16`. You can also type your own.
- Arm **Tap record** and tap hits in with <kbd>A</kbd>–<kbd>L</kbd> while the song plays. The whole take undoes in one step.
- Drag the bars in the Volume lane to set hit volumes, or use the Ramp tool to draw a fade across a section.
- Mute, solo and balance lanes in the Mixer.
- Loop a section and slow it down to 25% without changing the pitch.
- Turn on **Skin sounds only** to hear the map the way players who ignore beatmap hitsounds will.
- Click the selection readout to copy a modding timestamp like `00:42:123 (1,2) -`.

Press <kbd>F2</kbd> for the **Overview**. It shows every diff in the mapset as a row under the song, colored by star rating, with its hitsounds drawn inside. You can listen to any diff from there, and double-click one to open it in the editor.

### One set of hitsounds for the whole spread

<p align="center">
<img src="docs/screenshots/readme/shared-base.png" alt="The Shared Base layer window, showing matched, empty and orphaned counts for the Hard and Normal difficulties" width="600">
</p>

Hitsound one diff, then capture it as the **Shared Base**. dawsu! lines it up against every other diff and tells you how many hits matched, how many objects were left empty, and how many hits had no object to land on.

- Lane rules let you fix up a single diff without touching the others. A rule can mute or swap a lane, or add and remove single hits, across the whole diff or just one section.
- Section volume is done with green lines only, so it doesn't add sample files to the mapset.

### A review before every export

<p align="center">
<img src="docs/screenshots/readme/export-review.png" alt="The Export review window, with a coverage bar, a Listen button, the .osu diff count and a passed read-back check" width="100%">
</p>

**Export…** doesn't write anything until you've seen what it will do.

- Each diff gets a coverage bar, a **Listen** button and a line-by-line `.osu` diff.
- Before writing, dawsu! reads its own output back and checks the `.osu` file, the objects and red lines, the hitsounds and volumes, and the sample files. If a check fails, the export is blocked.
- **Auto-fix samples** trims leading silence and pads samples shorter than 25 ms. dawsu! also flags MP3 hitsounds and sample rates above 48 kHz.
- You can export straight into the mapset or into a separate hitsound-only folder, as 16-bit WAV, 32-bit float WAV or Ogg Vorbis.
- Leftover sample files are listed first, then moved to a folder outside the mapset instead of being deleted.

### Keysounds in a piano roll

<p align="center">
<img src="docs/screenshots/keysounds.png" alt="The Keysounding piano roll, with a melody track over the hit objects and a velocity lane underneath" width="100%">
</p>

Switch to **Keysounds** and the lanes become a piano roll on the same timeline as your objects.

- Play notes with the built-in `.sf2` and `.sfz` sampler, or with any VST3 instrument.
- Click notes in, play them on your computer keyboard (<kbd>Alt</kbd>+<kbd>K</kbd>), record a MIDI keyboard, import a `.mid`, or pull the keysounds out of an osu!mania diff.
- When you bounce, identical notes are merged into one sample, and a gauge shows how big the `.osz` is getting.
- A chord that lands on a single object can be flattened into one sample or reduced to its top note.

### Drum kits

Switch to **Drums** to work with drum names instead of sample filenames.

- Start from one of 11 built-in drum maps, or import a drum map you already have (`.drm` or `.nka`).
- Load a VST3 drum plugin, play it live on your lanes, then bounce the kit into samples osu! can use.
- Click **+ Stem** to separate the drums from the song on your own CPU, and press <kbd>T</kbd> to switch between the song and the drums. Nothing is uploaded.

> [!IMPORTANT]
> **dawsu! never places hits for you.** The drum stem only helps you hear the drums, and every hit in your map is one you put there. That's deliberate: the Ranking Criteria have rules about automated tools.

### Works with osu!

- **Open from osu!** picks up the map you have open in the osu!stable editor, or the one you sent out of osu!lazer with **Edit externally**.
- If you save in osu! while the same map is open in dawsu!, your work isn't overwritten. dawsu! reloads when you have no unsaved edits, and asks you which version to keep when you do.
- After a save, dawsu! can reload the osu!stable editor for you.
- Use osu! editor shortcuts or DAW-style ones. Everything can be rebound, and <kbd>Ctrl</kbd>+<kbd>K</kbd> searches every command.

## Install

<p align="center">
<img src="docs/screenshots/readme/start-screen.png" alt="The dawsu! Start screen, with cards to open a map, start a new hitsound difficulty, open from osu! or try the practice mapset" width="100%">
</p>

1. Download the Setup installer or the Portable ZIP from the [Releases page](https://github.com/YogeGod/dawsu-rs/releases).
2. Run it. Alpha builds aren't code-signed yet, so Windows SmartScreen may warn you. Click **More info → Run anyway**. If you want to be sure the download is genuine, check it against `SHA256SUMS.txt` on the same page first.
3. On the Start screen, work through the **Ready** bar: pick your audio output, your osu! Songs folder and your shortcut style.
4. Click **Try practice mapset** to get a feel for the editor. When you're ready, open one of your own maps and either edit a diff directly or start a blank `[Hitsounds]` diff.

## Guides

| Guide | What it covers |
| --- | --- |
| [Setting Up](docs/wiki/Setting-Up.md) | Installing, audio output, Songs folder, shortcuts and connecting with osu! |
| [First Project](docs/wiki/First-Project.md) | The timeline, placing and tapping hits, volumes and saving |
| [Shared Base & Export](docs/wiki/Shared-Base-and-Export.md) | Sharing hitsounds across diffs, lane rules, volume curves and the Export review |
| [Drums, Stems & Keysounds](docs/wiki/Drums-Stems-and-Keysounds.md) | Drum maps, VST3 kits, drum stems, the piano roll and MIDI |
| [FAQ](docs/wiki/FAQ.md) | File safety, backups, osu!stable and osu!lazer, updates |
| [Reporting Bugs](docs/wiki/Reporting-Bugs.md) | Where the crash logs are and what makes a useful report |

## What to expect

- dawsu! is an alpha. Use the practice mapset or a copy of your map until you trust it, especially with a set you're about to submit.
- Editing is for osu!standard diffs. osu!mania diffs can be imported as keysounds.
- It runs on Windows only for now. macOS and Linux are planned.
- There's no account and no telemetry. dawsu! only goes online to check GitHub for updates and, if you ask for drum stems, to download the separation model once. [PRIVACY.md](PRIVACY.md) has the details.
- Updates are checked against `SHA256SUMS.txt` before they're installed.

## Feedback

If something breaks, or just doesn't fit how you hitsound, please [open an issue](https://github.com/YogeGod/dawsu-rs/issues). The [Reporting Bugs](docs/wiki/Reporting-Bugs.md) guide shows where the crash logs are.

## License and credits

- dawsu!'s code is licensed under [GPL-3.0-or-later](LICENSE).
- Standard builds include osu!'s 21 default hit and slider sounds, unchanged from `ppy/osu-resources`, under **CC BY-NC 4.0**. They're kept apart in [assets/osu-defaults-cc-by-nc/](assets/osu-defaults-cc-by-nc/) with their own [LICENSE.txt](assets/osu-defaults-cc-by-nc/LICENSE.txt), and a build that includes them must not be sold.
- Everything else is listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

dawsu! is a community tool. It isn't affiliated with or endorsed by ppy Pty Ltd.

<details>
<summary><b>Building from source</b></summary>

<br>

You need [Rust](https://rustup.rs) (the pinned version installs itself), the MSVC C++ build tools, and LLVM for `libclang`.

```powershell
cargo run -p dawsu-native --release --locked
```

Add `--no-default-features` to build without the CC BY-NC default sounds and the drum-stem feature. VST3 hosting also needs the helper in `native/vst3-host`, built with CMake and the Steinberg VST 3 SDK.

</details>
