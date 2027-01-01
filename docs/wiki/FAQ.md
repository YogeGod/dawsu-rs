# Frequently Asked Questions

[← README](../../README.md) &nbsp;|&nbsp; [Setting Up](Setting-Up.md) · [First Project](First-Project.md) · [Shared Base & Export](Shared-Base-and-Export.md) · [Project Files](Project-Files.md) · [Drums, Stems & Keysounds](Drums-Stems-and-Keysounds.md) · **FAQ** · [Reporting Bugs](Reporting-Bugs.md)

Quick jump: [File Safety](#file-safety) · [Editing & Export](#editing--export) · [Stems & Ranking Criteria](#stems--ranking-criteria) · [Setup, Updates & Platform](#setup-updates--platform)

---

## File Safety

### Does dawsu! modify my `.osu` files when I open them?

No. Opening a difficulty only reads it into memory. Your existing `.osu` files stay as they are until you press **Save** (<kbd>Ctrl</kbd>+<kbd>S</kbd>), apply changes across difficulties in **Shared Base**, or run **Export** (**File → Export…**) to **My difficulties**. Before overwriting any `.osu` file, dawsu! backs up the original outside your mapset folder and leaves unedited lines byte-identical.

Starting a new hitsound difficulty is different because it adds a file. When you click **Custom samples only**, **12 osu! default lanes**, or **Drum VST3 kit**, dawsu! creates a new `[Hitsounds]` `.osu` file in the mapset folder right away.

### How can I try dawsu! without risking my maps?

On the start screen, click **Open practice map**. It opens a temporary two-difficulty synthetic sandbox (`[Hard]` and `[Normal]`) with built-in audio and samples, completely isolated from your Songs folder, recent list, projects, and backups.

### Where does dawsu! store projects, Shared Base data, stems, crash logs, and backups?

Everything dawsu! creates for itself lives in its app data folder (`%LOCALAPPDATA%\dawsu-rs` on Windows), never inside your osu! mapset folder — keeping your mapset clean for osu! Ranking Criteria. See [PRIVACY.md](../../PRIVACY.md) for the full list and how to delete it.

You can also export into a standalone **Hitsound-only folder** in the Export window if you want to inspect the output before touching your real mapset.

### How do I keep a whole project in one file, or move it to another computer?

Pick **File → Save project as…**. It makes one `.dawsuhs` file with the mapset, the song, your samples, lanes, effects, Shared Base and keysounds. Open it in dawsu! on any computer. Plug-ins and SoundFonts are not in it. See [Project Files](Project-Files.md).

### Can I undo a mistake across the whole mapset?

Yes. Beyond normal <kbd>Ctrl</kbd>+<kbd>Z</kbd> Undo/Redo (which survives Save), **File → Backups & Revert → Revert mapset to original…** brings the difficulties back as they were when dawsu! first opened the mapset. You choose which deleted ones come back, and a map that you uploaded since then keeps its ids. dawsu! saves a backup first, so **Undo revert** in the same menu can restore your work.

### Can I delete a hitsound difficulty that dawsu! made?

Yes. Right-click its tab above the timeline and choose **Delete difficulty…** (in a narrow window: click the difficulty name, then **Delete difficulty**). dawsu! shows what goes and what stays, and asks first. It only deletes a difficulty that it made itself and that nothing else changed since. A copy of the difficulty and of dawsu!'s records about it goes to `backups\deleted-difficulties` in the app data folder. Sounds stay. In a project, only the project's copy goes.

### What if I move or rename a mapset folder in my Songs folder?

Just open the map from its new place. dawsu! finds what it kept and brings it along. If it does not, click **Locate…** beside the song under **Recent** and pick the new folder.

---

## Editing & Export

### Which osu! clients and modes does dawsu! support?

- **Ruleset:** dawsu! follows **osu!lazer**'s timing, slider, combo, and audio rules as its source of truth, while keeping exported `.osu` files and 16-bit WAV / Ogg Vorbis samples compatible with **osu!stable**.
- **Game modes:** Editing and intake target **osu!standard** difficulties. You can also import keysounds from an osu!mania (Mode 3) difficulty via **File → Import mania hitsounds…**.
- **Client links:** Works with **osu!stable** (window detection / <kbd>Ctrl</kbd>+<kbd>L</kbd> reload + Mapping Tools IPC) and **osu!lazer** (**File → Edit externally**).

### How does the green-line-only Volume curve differ from editing hit volumes?

Editing individual hit volumes (or dragging bars in the timeline's **Volume** panel) adjusts the loudness baked into per-object or mixed samples. The **Volume curve** in **Map → Shared Base layer…** (or the **Mapset Overview** via <kbd>F2</kbd>) scales only `[TimingPoints]` green lines using linear ramps or step holds, so shaping section loudness creates zero extra sample files.

### What is the pre-write read-back check in Export?

Before **Export** overwrites any mapset file or writes a **Hitsound-only folder**, dawsu! reads its own output back and runs a four-part check — **Valid .osu file**, **Hit objects & red lines**, **Hitsounds & volumes**, and **Sample files**. If anything fails, export is blocked and **Read-back check failed — Export blocked** explains which difficulty and timestamp failed.

---

### Why are some hitsounds quieter in playback than their volume?

Because osu!stable plays them that way, and playback in dawsu! sounds like osu!stable. It changes only what you hear, never the map.

| | Plays at |
| --- | --- |
| Hitnormal | 80% of its volume |
| Whistle and clap | 85% of its volume |
| Finish, slider sounds, files named on a circle | Its own volume |
| A volume under 8% | Counts as 8% |
| Object at the left or right edge | The far ear gets 60% |
| One file many times at once | The last 8 ring, the oldest stops |
| Green line inside a slider | Ticks take its number and volume, the slide only its number |

The numbers come from recordings of osu!stable, played with Auto. Left and right was recorded for circles, and dawsu! plays the start, reverses and end of a slider the same way. Slides and ticks stay in the middle. Sounds from a VST3 drum instrument are never turned down and stay in the middle.

osu!lazer is different: it plays every sound at its own volume, lets fewer copies of one file ring, and ignores green lines inside a slider.

## Stems & Ranking Criteria

### Does AI drum stem separation upload my music anywhere?

No. **Playback → Separate drums (AI)…** runs 100% locally on your CPU using the HT-Demucs ONNX model. The model and runtime (about `287 MB` together: `166 MB` model, `121 MB` runtime package) are downloaded once from official releases only when you ask for it, verified against pinned SHA-256 hashes, and can be removed anytime from the same dialog. See [PRIVACY.md](../../PRIVACY.md) for details.

### Does + Stem place hitsounds for me?

No. The drum stem is only a listening aid — it helps you hear quiet or buried percussion while you place every hit yourself. dawsu! never detects, generates, or places hits for you. osu!'s Ranking Criteria have rules on generative and automated tools for hit objects, timing, and hitsounds; read the current [Ranking Criteria](https://osu.ppy.sh/wiki/en/Ranking_criteria) before you submit.

---

## Setup, Updates & Platform

### Why did Windows SmartScreen warn when launching the installer or EXE?

Beta builds are not commercially code-signed yet. Always download directly from the [GitHub Releases page](https://github.com/YogeGod/dawsu-rs/releases) and verify the file hash against `SHA256SUMS.txt` if you want extra peace of mind.

### How do updates work?

By default, dawsu! checks GitHub Releases quietly when it launches (you can toggle **Check for updates automatically** in **Preferences → Updates**). On Windows, dawsu! can install the new version for you when you close it. It checks the Setup installer or Portable ZIP against `SHA256SUMS.txt` first. See [PRIVACY.md](../../PRIVACY.md) for what the update check sends.

### Can I switch between osu! editor shortcuts and DAW shortcuts?

Yes — open **Preferences → General** (or **Preferences → Shortcuts**) to switch between **osu! editor controls** and **DAW-like keys** anytime, rebind individual commands, or press <kbd>Ctrl</kbd>+<kbd>K</kbd> (**View → Command palette…**) to run any action from the command palette.

### Does dawsu! run on Linux or macOS?

**Linux (x64):** yes, on Ubuntu 22.04, Debian 12, Fedora 36 and newer systems. Some things work on Windows only: third-party VST3 plugins, everything that talks to osu!stable (opening a map from its editor, reloading it after a Save, Live Sync's play and seek), and updates that install by themselves. On Linux, dawsu! tells you about a new version, and **Open release page** in **Preferences → Updates** takes you to the new package.

**macOS:** not right now. The last macOS build is in [`v2.1.0-beta.1`](https://github.com/YogeGod/dawsu-rs/releases/tag/v2.1.0-beta.1).

---

**Next:** Found something broken? See [Reporting Bugs →](Reporting-Bugs.md)
