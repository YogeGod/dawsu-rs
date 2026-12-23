# Frequently Asked Questions

[← README](../../README.md) &nbsp;|&nbsp; [Setting Up](Setting-Up.md) · [First Project](First-Project.md) · [Shared Base & Export](Shared-Base-and-Export.md) · [Drums, Stems & Keysounds](Drums-Stems-and-Keysounds.md) · **FAQ** · [Reporting Bugs](Reporting-Bugs.md)

Quick jump: [File Safety](#file-safety) · [Editing & Export](#editing--export) · [Stems & Ranking Criteria](#stems--ranking-criteria) · [Setup, Updates & Platform](#setup-updates--platform)

---

## File Safety

### Does dawsu! modify my `.osu` files when I open them?

No. Opening a difficulty only reads it into memory. Nothing is written to your mapset until you press **Save** (<kbd>Ctrl</kbd>+<kbd>S</kbd>), apply changes across difficulties in **Shared Base**, or run **Export** (**File → Export…**) into **This mapset**. Before overwriting any `.osu` file, dawsu! backs up the original outside your mapset folder and leaves unedited lines byte-identical.

### How can I try dawsu! without risking my maps?

On the start screen, click **Practice mapset**. It opens a temporary two-difficulty synthetic sandbox (`[Hard]` and `[Normal]`) with built-in audio and samples, completely isolated from your Songs folder, recent list, projects, and backups.

### Where does dawsu! store projects, Shared Base data, stems, crash logs, and backups?

Everything dawsu! creates for itself lives in its app data folder (`%LOCALAPPDATA%\dawsu-rs` on Windows), never inside your osu! mapset folder — keeping your mapset clean for osu! Ranking Criteria. See [PRIVACY.md](../../PRIVACY.md) for the full list and how to delete it.

You can also export into a standalone **Hitsound-only folder** in the Export window if you want to inspect the output before touching your real mapset.

### Can I undo a mistake across the whole mapset?

Yes. Beyond normal <kbd>Ctrl</kbd>+<kbd>Z</kbd> Undo/Redo (which survives Save), **File → Revert mapset to original…** restores every `.osu` file in the mapset back to the snapshot captured when dawsu! first opened it — and saves a pre-revert backup first so **File → Undo revert** can restore your work if needed.

### What if I move or rename a mapset folder in my Songs folder?

On the start screen, click **Locate…** beside the song under **Recent**. dawsu! searches your configured Songs folder (or lets you pick the new folder directly) and migrates your saved project settings and Shared Base layer automatically.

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

Because osu!stable plays them that way, and dawsu! sounds like osu!stable from the start. Click **osu!lazer** beside **Pitch** at the bottom to hear every sound at its own volume. In a narrow window both are in the menu of the speed button. The switch changes only what you hear, never the map.

| | osu!stable | osu!lazer |
| --- | --- | --- |
| Hitnormal | 80% of its volume | As set |
| Whistle and clap | 85% of its volume | As set |
| Finish, slider sounds, files named on a circle | As set | As set |
| Lowest volume | Under 8% counts as 8% | Under 5% counts as 5% |
| Object at the left or right edge | The far ear gets 60% | Same in both ears |
| One file many times at once | The last 8 ring, the oldest stops | The last 5 ring, the oldest stops |
| Green line inside a slider | Ticks take its number and volume, the slide only its number | Nothing changes |

The numbers come from recordings of both games, played with Auto. Left and right was recorded for circles, and dawsu! plays the start, reverses and end of a slider the same way. Slides and ticks stay in the middle. In osu!lazer it depends on **Hitsound stereo separation**, which dawsu! takes as off. `tools/play-rules` has the test map, so you can measure it again.

Some things still play the same with both:

- A timing line without a sample set plays Soft. osu!lazer plays Normal, and osu!stable plays Soft in one of our test maps and Normal in the other. dawsu! warns about such lines when you open the map.
- A circle with its own file name plays without its clap, as in osu!stable. osu!lazer plays the clap too.
- Sounds from a VST3 drum instrument are never turned down and stay in the middle.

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

By default, dawsu! checks GitHub Releases quietly when it launches (you can toggle **Check for updates automatically** in **Preferences → Updates**). Both the Setup installer and Portable ZIP are always verified against `SHA256SUMS.txt` before installing on close. See [PRIVACY.md](../../PRIVACY.md) for what the update check sends.

### Can I switch between osu! editor shortcuts and DAW shortcuts?

Yes — open **Preferences → General** (or **Preferences → Shortcuts**) to switch between **osu! editor controls** and **DAW-like keys** anytime, rebind individual commands, or press <kbd>Ctrl</kbd>+<kbd>K</kbd> (**View → Command palette…**) to run any action from the command palette.

### Is macOS or Linux supported yet?

Yes — Beta builds are published for **Windows 10/11 (x64)**, **macOS (ARM64 & Intel)**, and **Linux (x64)**. Third-party VST3 plugin hosting is Windows-only for now, while macOS and Linux run the built-in synth, SoundFonts, Sample Editor, and all core beatmap workflows natively.

---

**Next:** Found something broken? See [Reporting Bugs →](Reporting-Bugs.md)
