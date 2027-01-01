<div align="center">

<img src="docs/screenshots/readme/logo.png" alt="dawsu! logo" width="96" height="96">

<h1>dawsu!</h1>

<p><b>A hitsound and keysound editor for osu! mappers.</b></p>

<p>
Put your samples on a real timeline, right under your circles and waveform. Draw hits where you hear them, spread them across every diff without the 18K mania workaround, and listen to the result before a single <code>.osu</code> file changes.
</p>

<p>
<a href="https://github.com/YogeGod/dawsu-rs/releases"><img alt="Latest release" src="https://img.shields.io/github/v/release/YogeGod/dawsu-rs?include_prereleases&amp;label=download&amp;style=flat-square&amp;logo=github&amp;logoColor=ffffff&amp;color=ff66aa&amp;labelColor=1b1b1e"></a>
<a href="#install"><img alt="For Windows and Linux, x64" src="https://img.shields.io/badge/platform-Windows%20%2B%20Linux%20x64-4fc3f7?style=flat-square&amp;labelColor=1b1b1e"></a>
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

<a href="https://youtu.be/PlX7m1KPQ_Y"><img src="docs/screenshots/readme/launch-video.jpg" alt="Watch the dawsu! launch video on YouTube: a drummer plays in front of the dawsu! timeline, with the words Hitsound your maps" width="100%"></a>

<sub>▶ <a href="https://youtu.be/PlX7m1KPQ_Y"><b>Watch the launch video</b></a> (3:09, on YouTube). Turn the sound on.</sub>

<br><br>

<img src="docs/screenshots/readme/drums-volume.png" alt="The dawsu! timeline in Drums mode: hit circles over the song waveform, one colored lane for each drum, and the volume of every hit as a bar underneath" width="100%">

<sub>Your circles and waveform up top, one lane for each drum in the middle, and the volume of every hit underneath.</sub>

</div>

<br>

> [!NOTE]
> **2.6 Beta (`v2.6.0-beta.1`) for Windows (x64) and Linux (x64).** It edits osu!standard and osu!catch diffs, and imports hitsounds from osu!mania diffs. VST3 plugins and everything that talks to osu!stable work on Windows only. macOS is paused; its last build is [`v2.1.0-beta.1`](https://github.com/YogeGod/dawsu-rs/releases/tag/v2.1.0-beta.1). Try it on the built-in practice mapset or a copy of your map first, and [report anything odd](docs/wiki/Reporting-Bugs.md).

---

## Why use it

If you've hitsounded a full spread in osu!, you know the drill: clicking objects one by one with `W`/`E`/`R`, juggling `C1`/`C2` indexes and green lines — or building an 18K mania HS diff, bouncing it through a copier, cleaning up barcoding, and remembering to delete `[Hitsounds]` before nomination.

**dawsu!** puts that whole workflow on one timeline. Every sample gets a lane, every diff plays back live, and nothing touches your mapset until you've heard it and seen what changes.

| The usual way | In dawsu! |
| :--- | :--- |
| Click objects one by one for samplesets, additions, and `C1`/`C2` indexes | Draw hits straight onto named sample lanes under your circles and sliders |
| Build an 18K mania HS diff and run a copier | Hitsound one diff and export it to the whole spread. Every diff shows what fits and what doesn't |
| Fix the lowdiffs by hand, and lose the fixes with the next copy | Change a sound in one diff, and the next export keeps it |
| Place green lines by hand for section volumes, then clean up barcoding | Draw a volume curve and write clean green lines, keeping `5%` slider-end mutes intact |
| Save and hope, or open the `.osu` in Notepad to see what changed | Listen to every diff and read the exact `.osu` changes before anything is written |

---

## Your maps are safe

<table>
<tr>
<td width="50%" valign="top">
<b>Opening a map never touches it</b><br>
Your existing diffs stay as they are until you save or export.
</td>
<td width="50%" valign="top">
<b>Only your edits change</b><br>
Your circles, sliders, and red lines stay where they are, and every line you didn't touch stays byte-for-byte identical.
</td>
</tr>
<tr>
<td width="50%" valign="top">
<b>Backups stay out of your mapset</b><br>
Every overwritten <code>.osu</code> is backed up to dawsu!'s app data folder (<code>%LOCALAPPDATA%\dawsu-rs</code> on Windows) first, keeping your Songs folder clean for Mapset Verifier.
</td>
<td width="50%" valign="top">
<b>Back to the original</b><br>
<b>File → Backups &amp; Revert → Revert mapset to original…</b> takes the whole mapset back to how it was when you first opened it in dawsu!. <b>Undo revert</b> brings your saved files back.
</td>
</tr>
<tr>
<td width="50%" valign="top">
<b>Unsaved hits and keysounds survive a crash</b><br>
dawsu! keeps a recovery copy while you work. When you open the map again, it asks whether to continue with it. The start screen offers it, too.
</td>
<td width="50%" valign="top">
<b>Rename and move what you like</b><br>
Rename a diff or move the mapset folder, and your lanes, faders and keysounds are still there.
</td>
</tr>
</table>

> [!TIP]
> Want to poke around without risking a real map? Click **Open practice map** on the start screen for a built-in two-diff sandbox.

---

## Features

### Hitsounding on a timeline

Every sample in your mapset becomes a lane, grouped into **Normal**, **Soft**, and **Drum**. Your circles, sliders, and song waveform sit right above the lanes, so you're always looking at the song and the mapped rhythm together.

<table>
<tr>
<td width="50%" valign="top">
<b>Drawing &amp; timing</b>
<ul>
<li>Draw, move, mute, and erase hits, or drag a smooth fade across a section with <b>Ramp</b>. Slider slides, whistles, and ticks have lanes of their own.</li>
<li>Snap to the beat grid or onto hit objects, from <code>1/1</code> to <code>1/16</code>, triplets, or custom divisors like <code>1/5</code> and <code>1/7</code>.</li>
<li>Turn on <b>Playback → Tap record (A–;)</b> and play lanes live with those keys while the song rolls, or press Record and use a MIDI controller. One <kbd>Ctrl</kbd>+<kbd>Z</kbd> takes the whole take back.</li>
<li>Drag lanes into the order you like, several at once, and give lanes and folders their own colors.</li>
<li>Keep a hit you use a lot with <b>Save hit for reuse…</b> and drop it in anywhere.</li>
<li>Already have a mania HS diff? <b>Import mania hitsounds…</b> puts its hits on your lanes.</li>
<li>Only want osu!'s 12 skin sounds? <b>Default hitsounding</b> keeps you to them.</li>
<li>Click the selection readout in the top bar to copy a modding timestamp like <code>00:42:123 (1,2) -</code>.</li>
</ul>
</td>
<td width="50%" valign="top">
<b>Listening</b>
<ul>
<li>Playback sounds like osu!stable, volumes and left/right included. MP3 and OGG songs line up with your hits as they do in osu!.</li>
<li>Set the volume of each hit, or draw one <b>Line</b> for a whole section.</li>
<li>Slow a hard part down to 25% without changing its pitch. Loop a range, or skip it.</li>
<li>Flip on <b>Skin sounds only</b> to hear the map like players who turn on <i>Ignore beatmap hitsounds</i>.</li>
<li><b>Map preview</b> plays the map next to your lanes, osu!catch included.</li>
<li>Press <kbd>F2</kbd> for the <b>Overview</b>: every diff of the spread under the song, and what differs from your main diff. Click a row to unfold it, double-click to edit.</li>
</ul>
</td>
</tr>
</table>

<p align="center">
<img src="docs/screenshots/readme/overview-differences.jpg" alt="The Overview of a song with five difficulties. The Hitsounds difficulty is full of hits, and the four others show hollow diamonds and how many hits differ" width="100%">
<br>
<sub>Overview (<code>F2</code>) before the hitsounds are copied: hollow red hits are missing, yellow ones differ from the main diff.</sub>
</p>

### One set of hitsounds for the whole spread

<p align="center">
<img src="docs/screenshots/readme/spread-copied.jpg" alt="The same Overview after the export: all four difficulties show the hits and say Matches" width="100%">
<br>
<sub>The same song after one export. Every diff gets the hits it has objects for.</sub>
</p>

- Hitsound one diff, your top diff or a blank `[Hitsounds]` diff, and **Export…** brings it to the others. Or switch on **Also export to my difficulties** in the menu next to **Save**, and every <kbd>Ctrl</kbd>+<kbd>S</kbd> does it.
- **Your changes stay.** Take a clap away in `[Easy]` or turn a cymbal down there, and the next export leaves it that way.
- Busy cymbals drowning your lowdiffs? The **Shared Base** has lane rules that mute or swap a lane in one diff, without touching the others.
- Shape verses and choruses with a volume curve. It exports as green lines only, so your `.osz` gets no extra samples.

### See what every difficulty gets before you export

<p align="center">
<img src="docs/screenshots/readme/export-window.png" alt="The Export window: one difficulty is open and shows all its hits on a small timeline, with a Listen button and the number of lines that change in the file" width="80%">
<br>
<sub>How many hits a difficulty gets, where they land, and what changes in its file.</sub>
</p>

- Every diff has a row with a **Listen** button. Open it to see each hit on a small timeline, why some don't fit, and the lines of the `.osu` file that change.
- Export into the `.osu` files of your mapset, one `.osz` with the whole mapset, a separate hitsound-only folder, or a MIDI file. New samples are WAV or OGG, your pick.
- Mute slider ends without a hit with `5%` green lines. A lone whistle, finish, or clap plays without the skin's hitnormal under it, unless you want it there.
- **Trim and fix samples** takes the silence before a sound away, so hits don't chew into tight OD windows, and makes samples under 25 ms long enough for the Ranking Criteria.
- Before writing, dawsu! reads its own output back: the `.osu` is valid, objects and red lines stayed put, every hitsound is right, and every sample exists. If a diff looks wrong, Export waits until you switch it off.
- **Move unused samples out** takes samples that no diff plays out of your mapset, with a backup first.

<table>
<tr>
<td width="60%" valign="middle" align="center">
<img src="docs/screenshots/readme/ranking-criteria.png" alt="The Difficulty panel beside the timeline, with a list of Ranking Criteria warnings and the time of each. The volume line is open below the lanes" width="100%">
</td>
<td width="40%" valign="top">
<b>Ranking Criteria while you work</b>
<p>The <b>Difficulty</b> panel lists what a modder would point out, such as slider heads that are too quiet. Click a time and the timeline jumps there.</p>
<p>Is Mapset Verifier open? <b>Verify with Mapset Verifier</b> brings its results into the same panel.</p>
</td>
</tr>
</table>

### Mixer and effects

<p align="center">
<img src="docs/screenshots/readme/mixer-effects.png" alt="The Mixer under the timeline: a fader and a meter for every lane, with FabFilter Pro-Q 3 and Saturn 2 on the kick, snare and hi-hat lanes" width="100%">
<br>
<sub>A fader and a meter for every lane, with its effects above.</sub>
</p>

- Mute, solo, and balance every lane. With **Q-Link**, the faders of all selected lanes move together.
- Put up to 8 VST3 effects on a lane (Windows). Click one to open it, right-click it to switch it off, or drag it onto another lane to copy it.
- osu! plays your samples without the Mixer, so **Write into sounds…** makes new versions with the volume and the effects in them. Listen to each one before and after. <kbd>Ctrl</kbd>+<kbd>Z</kbd> brings the old sounds back.

### Built-in Sample Editor

Click **`e`** on a Mixer lane, or right-click a lane and pick **Edit sample…**. Nothing changes until you bounce.

<p align="center">
<img src="docs/screenshots/readme/sample-editor-effects.png" alt="The Sample Editor with a snare: two VST3 effects on the left, the Equalizer with four colored bands in the middle, and the waveform below" width="85%">
<br>
<sub>A snare with two VST3 effects, the four-band equalizer, and its waveform.</sub>
</p>

- **Channel Strip:** pitch (`-24` to `+24` semitones), length (`0.25×` to `4×`), attack and sustain, compressor, gain, normalize, and a limiter.
- **Equalizer:** drag four bands on the curve, plus a low cut and a high cut.
- **Fades & Trim** and **Layer B:** cut the silence before a sound, fade, reverse, or put a second sample under the first.
- **Inserts:** the same VST3 effects as in the Mixer (Windows). Long reverbs and echoes ring out for up to 4 seconds.
- Then **Bounce & Replace lane**, **Bounce to new lane**, or **Save WAV copy…**. The **osu! RC** badge checks the sample against the Ranking Criteria.

### Drum kits

Switch to **Drums** if you'd rather see *Kick*, *Snare*, and *Crash* than raw sample filenames.

<p align="center">
<img src="docs/screenshots/readme/drum-lanes.png" alt="Drum lanes in Drums mode. The snare is unfolded into three lanes: center, rimshot and ghost note" width="100%">
<br>
<sub>One snare, unfolded into center, rimshot, and ghost note. Folded, soft hits are small and dark, hard ones big and bright.</sub>
</p>

- 11 drum maps are built in, with the default osu! kit and the Net0 hitsound kit among them. You can also load `.drm`, `.nka`, and `.dawsudrum` maps.
- Put several sounds of one drum on a lane that unfolds, each with its own sample.
- Load a VST3 drum plugin (Windows), play it live on your lanes, and turn it into osu!-ready samples: ghost note, medium, and hard hit if you like.
- Click **Drums** next to **Song** in the song row (**+ Stem** in a narrow window) to split the drums out of the song on your own PC. It's one download of about 287 MB, and your song is never uploaded. Press <kbd>T</kbd> to flip between the song and the drums.

<table>
<tr>
<td width="56%" align="center" valign="top">
<img src="docs/screenshots/readme/hitsound-pack.png" alt="Make hitsound pack from kit: a list of 18 drum sounds with their osu! files, and the Sample Editor for the selected hi-hat" width="100%">
<br>
<sub><b>Make hitsound pack from kit:</b> pick the osu! file for each drum, tune, trim, and EQ it, and save the pack.</sub>
</td>
<td width="44%" align="center" valign="top">
<img src="docs/screenshots/readme/drum-notes.png" alt="Part of Drum Map Setup: every drum with its note, sample, osu! lane and color" width="100%">
<br>
<sub><b>Drum Map Setup:</b> which note, sample, osu! lane, and color each drum has.</sub>
</td>
</tr>
</table>

> [!IMPORTANT]
> **dawsu! never places hits for you.** The drum stem only helps you hear buried percussion — every hit in your map is still placed by hand. The osu! Ranking Criteria forbid automated hitsound placement, and dawsu! respects that line.

### Keysounds in a piano roll

Switch to **Keysounds** and the lanes turn into a piano roll right under your hit objects.

<table>
<tr>
<td width="50%" align="center" valign="top">
<img src="docs/screenshots/readme/piano-roll.png" alt="The Keysounds piano roll under the hit objects, with two tracks and a note being drawn" width="100%">
<br>
<sub>Notes line up with your hit objects. Each instrument gets its own track.</sub>
</td>
<td width="50%" align="center" valign="top">
<img src="docs/screenshots/readme/free-soundfonts.png" alt="The instrument menu with four free SoundFonts: upright piano, glass bells, Spanish guitar and synth drums" width="100%">
<br>
<sub>Four free SoundFonts, one click each. You may use them in ranked maps too.</sub>
</td>
</tr>
</table>

- Pick a free SoundFont, load your own `.sf2` or `.sfz`, or use any VST3 instrument (Windows).
- Draw (<kbd>3</kbd>) and split (<kbd>2</kbd>) notes, play them in with your computer keyboard (<kbd>Alt</kbd>+<kbd>K</kbd>) or a MIDI keyboard, or import a `.mid` file with its velocities and sustain pedal.
- Bounce into a `[Keysounds]` diff, or send the notes to your hitsound lanes. Identical notes share one sample, and a gauge shows how big your `.osz` gets, so you don't blow the upload limit.
- dawsu! flags notes 1–2 ms off snap and double sounds in a chord. A chord on one osu!standard object becomes one sample, so you need no storyboard hitsounds.

### Your whole project in one file

**File → Save project as…** makes one `.dawsuhs` file with the mapset, the song, your samples, lanes, effects, kit, and keysounds. Open it on another computer and pick up where you left off. Plugins and SoundFonts are not in it: dawsu! names the ones that are missing.

**Export…** then brings the hitsounds into osu! and leaves newer changes there alone. See [Project Files](docs/wiki/Project-Files.md).

### Works with osu!

- **Open from osu!** grabs the map you have open in the osu!stable editor (Windows), or the one you sent out of osu!lazer with **Edit externally**.
- Keep editing in osu! alongside dawsu! without losing work: dawsu! reloads when you have no unsaved edits, and asks which version to keep when you do. **Keep my edits** puts your unsaved hits on the version you saved in osu!.
- After a save, dawsu! can reload the osu!stable editor for you. **Live Sync** (experimental) follows playback and your hits live in osu!stable. Both are Windows only.
- Pick osu! editor controls or DAW-style shortcuts, change any key or mouse-wheel action, and press <kbd>Ctrl</kbd>+<kbd>K</kbd> to jump to any command.

---

## Install

<p align="center">
<img src="docs/screenshots/readme/song-list.png" alt="The start screen: a list of songs with their hitsounds on a timeline, and one song unfolded into its eight difficulties" width="100%">
<br>
<sub>The start screen shows your songs with their hitsounds. Click one to see its diffs, or press <b>Listen</b> to hear it without opening it.</sub>
</p>

Grab the latest **Windows** or **Linux** build from the [**Releases page**](https://github.com/YogeGod/dawsu-rs/releases). The macOS files below are from the older [`v2.1.0-beta.1`](https://github.com/YogeGod/dawsu-rs/releases/tag/v2.1.0-beta.1) release.

| Platform / Package | File | Best for |
| :--- | :--- | :--- |
| **Windows Setup installer** *(recommended)* | `*-windows-x64-setup.exe` | Most Windows mappers — per-user install, optional desktop shortcut and `.osu`/`.osz` associations |
| **Windows Portable ZIP** | `*-windows-x64-portable.zip` | Unzip anywhere and run `dawsu.exe` with no install |
| **Linux bundle** *(x64)* | `*-linux-x64.tar.gz` | Ubuntu 22.04, Debian 12, Fedora 36 or newer. Extract it and run `dawsu-install.sh`, then open dawsu! from your app menu |
| **macOS `.app` bundle** *(ARM64 & Intel, 2.1 only)* | `*-macos-arm64.tar.gz`, `*-macos-x64.tar.gz` | Extract `dawsu!.app` into `/Applications` |

1. **Run it.** Beta builds aren't code-signed yet — check `SHA256SUMS.txt` on the Releases page if you want to verify the download first. On Windows SmartScreen, click **More info → Run anyway**; on macOS Gatekeeper, allow it in **System Settings → Privacy & Security** (or clear quarantine with `xattr -cr dawsu!.app`). If nothing opens on Linux, see [Setting Up](docs/wiki/Setting-Up.md).
2. **Work through Setup.** Pick your audio output, osu! Songs folder, and shortcut style at the bottom of the start screen.
3. **Open a map.** Click **Open practice map** to get a feel for the timeline, or open one of your own maps to edit a diff directly or start a blank `[Hitsounds]` diff. A new `[Hitsounds]` diff is saved in your mapset folder as soon as you choose how to start it.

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
On Windows, dawsu! can update itself and checks the download against <code>SHA256SUMS.txt</code> first. On Linux it tells you when a new version is out. See <a href="CHANGELOG.md">CHANGELOG.md</a> for what changed.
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
- **pamuso:** Thank you, Nisico, for [pamuso](https://github.com/nisico3/pamuso), the library that reads and writes the notes and timing lines of your maps.
- **Third-party notices:** Listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

<details>
<summary><b>Building from source</b></summary>

<br>

Windows, macOS, and Linux are supported. You need [Rust](https://rustup.rs) (the pinned toolchain installs itself via `rust-toolchain.toml`), CMake, LLVM for `libclang` and Clang (on Windows the whole LLVM, not only `libclang`), and a C/C++ toolchain: MSVC on Windows, Xcode CLT on macOS, or `gcc`/`clang` with `pkg-config` and the ALSA, fontconfig, X11, Wayland, and xkbcommon dev libs on Linux.

```bash
cargo run -p dawsu-native --release --locked
```

Add `--no-default-features` to build without the CC BY-NC default sounds and the drum-stem feature. VST3 hosting (Windows only) also needs the helper in `native/vst3-host`, built with CMake and the Steinberg VST 3 SDK.

</details>

<br>

<p align="center">
<sub>dawsu! is a community tool — not affiliated with or endorsed by ppy Pty Ltd.</sub>
</p>
