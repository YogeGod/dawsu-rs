# Drums, Stems & Keysounds

[← README](../../README.md) &nbsp;|&nbsp; [Setting Up](Setting-Up.md) · [First Project](First-Project.md) · [Shared Base & Export](Shared-Base-and-Export.md) · [Project Files](Project-Files.md) · **Drums, Stems & Keysounds** · [FAQ](FAQ.md) · [Reporting Bugs](Reporting-Bugs.md)

Beyond sample-lane editing, **dawsu!** includes drum kit mapping and VST3 hosting, optional local AI drum stem separation, and an inline Keysounding Piano Roll.

---

## 1. Drums Mode & Drum VST3 Kits

Switch the mode bar from **Hitsounds** to **Drums** to work in drum-kit rows instead of raw `.wav` filenames. Click **Drums** again (or **View → Open drum map…**) to open **Drum Map Setup**, where you pick which lane each drum plays:

- **Auto-detect on open** builds a kit when you open Drums without a drum map. dawsu! checks the drum name it saved inside each WAV, then the filename. If neither tells it which drum to use, it listens for the pitch, attack and decay. China, Splash, Pedal Hat and Side Stick get their own rows when found. **Auto-detect now** asks before replacing your rows. It leaves the hits where you put them.
- **11 built-in drum map presets:** Includes `Default osu! kit (12 skin sounds)`, `Net0 hitsound kit`, `Full kit, all 12 samples`, and more. Columns default to **Mute**, **Listen**, **Sample**, and **osu! lane**; tick **Show MIDI columns** to reveal **In note**, **Out note**, and **Channel**.
- To move several rows in **Drum Map Setup**, <kbd>Ctrl</kbd>+click their names or <kbd>Shift</kbd>+click to select a range. Drag the grip on any selected row. The rows keep their order and **Undo** puts them all back.
- On the timeline, <kbd>Ctrl</kbd>+click the lanes of a drum, right-click and pick **Put selected drums in one lane**. Expand **Snare** to see **Ghost** underneath it. Draw the main hit on **Snare** whether the drum is open or folded. Each sound keeps the color you chose in Setup.
- Expand **Slider sounds** under **Song · objects** to edit slides, slide whistles and ticks while you work in Drums.
- **Ghost notes from one note:** In **Rebuild from instrument**, tick a sound and click **+ Split**. The bar shows velocity 1 to 127: drag an edge to say where a sound starts, click anywhere to hear that velocity, and drag the line in a part to set the velocity its hits play at. Right-click a part to rename or remove it. The sounds of one drum share a lane; untick **One lane that unfolds** for separate lanes. In **Make hitsound pack from kit**, sounds on one lane that unfolds keep their balance, so the ghost note stays softer.
- **Import & save maps:** In the **Drum Map Editor** (**Drum Map…** in the drum instrument menu), **Import…** reads `.drm`, `.dawsudrum`, and `.nka` drum maps, **Save .dawsudrum…** saves yours, **▶ Test** previews any drum through a loaded VST3, and choke groups (**None**, **A**, **B**) handle hi-hat / cymbal chokes.
- **Drum maps with samples:** When an imported `.dawsudrum` file carries its own samples, dawsu! stores them as a sample preset under `%LOCALAPPDATA%\dawsu-rs\drum-maps\sample-presets\` — nothing is copied into your mapset.
- **Musical Typing on drums:** Press <kbd>Alt</kbd>+<kbd>K</kbd> to play drum rows from your computer keyboard without recording, or arm a row to tap-record into it.
- **Drum VST3 instrument menu:** Click **Scan VST3** to find installed VST3 drum instruments, select one to hear mapped lanes played live by your VST3 plugin, and open **VST3 Settings & State…** when needed.
- **Bounce VST3 Kit…:** Render your VST3 drum performance into osu!-ready hitsound samples:
  - Set **Velocity mode** to **Group nearby strengths** or **Exact strengths**, give a drum its own number of files in the list if you want, and set **Format** to **Ogg Vorbis (.ogg · -1.5 dBFS)** or **16-bit WAV (.wav · -1.0 dBFS)**.
  - Enable **Auto-trim (-60 dBFS)** and **Uniform kit peak normalize**.
  - Click **Render preview**, watch the live **.osz size estimate** against osu!'s `10.0 MB` ranking ceiling, audition individual rendered samples, then click **Commit N Samples to [Hitsounds] →**. To do both in one click, use **Render and commit to [Hitsounds] →**: it stops at the preview when a sound is cut off or the files are too big.

### Take a Drum Kit to another map

1. Open a map and click **Drums → Kit → Save Drum Kit…**. You can also open **Drum Kits** at the bottom of **Drum Map Setup**. No VST is required.
2. Enter a name. **Save to library** adds the kit to the Kit menu on this computer. Use a new name to keep a second version. **Save to file…** writes a portable `.dawsukit` file instead.
3. On the other map, open **Drums → Kit** and pick the saved name or **Open Drum Kit file…**. Check the row and sample counts, number changes and warnings. If Soft Clap 2 already plays another sound, the preview shows the proposed replacement, for example Soft Clap 3.
4. **Cancel** leaves the map alone. **Load kit** replaces the drum rows in one undoable edit. Your existing hits and timing stay in place. **Save** keeps the kit on this difficulty. Samples used by hits go into the map folder. The other assigned samples stay available in dawsu! until you use them.

The kit carries row order, lane assignments, sample sets, additions, numbers, per-drum defaults and silent hitnormal choices. Assigned sample files travel with it. Skin sounds come from the receiving skin and may sound different. Turn off **Default Hitsounding** before using a kit. If you use an instrument, render its sounds first and switch **Output** to **Lane samples**. Restore missing files before saving. Songs, notes, mixer settings, effects and plug-ins stay behind.

### Set defaults for the kit you loaded

Open **Drum Map Setup → Drum sound defaults… → Current map**. Each row shows its sample and osu! lane, the default for this kit and what **Apply** would change. Pick a different default for **Snare Ghost** to leave **Snare** alone. Choose **Follow the drum family** to use the rule under **Families** again.

**Apply to this drum map** fills unassigned rows. Turn on **Replace current lanes** to move existing assignments and their hits too. Check the **Apply** column first. **Hits stay** warns you when a move would put two hits on top of each other and dawsu! needs to leave hits on their old lane. **Undo Apply** puts the rows and hits back.

### Pick which hits get a silent hitnormal

In the **Silent hitnormals** tab, choose **Kick + Snare + Toms**, then untick any sounds you want to exclude, such as **Snare Ghost**. Each difficulty keeps its own picks. Drums that play the same lane share one setting. The switch beside **Save** turns the feature on or off for all maps and remembers your picks.

If a picked snare and an unpicked hat land together, the hit gets one blank hitnormal. The hat on its own keeps osu!'s usual hitnormal. A hitnormal you placed yourself always plays.

### Replace a sample used in mixes

After you change a snare, save the open difficulty and export again to the other difficulties you want to update. dawsu! rebuilds mixes that use the changed sample. It keeps older mixes while another difficulty, storyboard, project or recovery copy needs them. When cleanup runs, it moves unused mixes it can verify it made to `%LOCALAPPDATA%\dawsu-rs\removed-samples`.

---

## 2. Optional AI Drum Stem Separation (`Separate drums (AI)…`)

To make dense tracks easier to hear when mapping drums or percussion:

- Click **+ Stem** on the `Song · objects` row or open **Playback → Separate drums (AI)…**.
- On first use, dawsu! downloads the verified HT-Demucs model (`166 MB`) and ONNX Runtime package (`121 MB`) — about `287 MB` once — into `%LOCALAPPDATA%\dawsu-rs` (checked against pinned SHA-256 hashes; see [PRIVACY.md](../../PRIVACY.md)) and separates the drums locally on your CPU. **Nothing is uploaded.**
- Press <kbd>T</kbd> anytime in the editor (or click the **Song** / **Drums** button that replaces **+ Stem**) to flip playback between the full song and the isolated drum stem.
- Already have a drum stem `.wav`/`.mp3`/`.ogg`? Use **Playback → Attach drum stem…** to load your own file, or **Playback → Clear drum stem** / **Remove downloaded model** inside the dialog to free disk space.

> [!IMPORTANT]
> **dawsu! never places hits for you.** The drum stem is a listening and waveform aid only — every hit in your map is one you placed yourself. That's deliberate: the osu! Ranking Criteria forbid automated hitsound placement.

---

## 3. Keysounding Piano Roll, SoundFont / SFZ & MIDI

<p align="center">
<img src="../screenshots/keysounds.png" alt="dawsu! Keysounding Piano Roll" width="100%">
<br>
<sub>Piano roll aligned to your hit objects, with velocity editing underneath.</sub>
</p>

Click **Keysounds** on the mode bar (or **Map → Keysounds & VST3…**) to swap the timeline into the **Keysounding Piano Roll** (click **Hitsounds** to return):

- **Free instruments:** Open the instrument menu and choose **Free SoundFonts**: an upright piano, glass bells, a Spanish guitar and synth drums. dawsu! downloads one when you click it and loads it on the track. All are public domain (CC0), so you may use the sounds in any map. **Free plug-ins…** lists free VST3 plug-ins with links to their makers; dawsu! installs none of them.
- **Instruments without extra plugins:** Click **Load SFZ / SF2…** to load any `.sfz` or `.sf2` SoundFont directly using dawsu!'s built-in sampler (with preset selection), or open the track's instrument menu (`▾`) and pick a plugin under **VST3 instruments** (click **Scan VST3** first if the list is empty). You can also test `.sf2`/`.sfz` files in **Preferences → MIDI Input & VST3**. dawsu! does not load samples that an `.sfz` file names with a network path (`\\server\…`), because anyone can have made the file. Put them beside it or on a drive, and change the path in the `.sfz` file.
- **Composing, recording & importing:**
  - Click in the grid to place notes, drag to move, drag the right edge to resize, right-click or press <kbd>Delete</kbd> to remove, and drag velocity bars underneath.
  - Toggle **Typing** (<kbd>Alt</kbd>+<kbd>K</kbd>) to play notes from your computer keyboard (<kbd>Z</kbd>/<kbd>X</kbd> shifts octave, <kbd>C</kbd>/<kbd>V</kbd> adjusts velocity).
  - Connect a hardware MIDI keyboard or drum pad in **Preferences → MIDI Input & VST3** and arm **MIDI Record** in the transport bar to record live against the playhead. Notes you record go to the view you are in, and stay in the difficulty you played them for: open another one while the recording is on, and dawsu! puts them in first and asks whether to save.
  - Import or export standard `.mid` files via **File → Import MIDI…** / **File → Export MIDI…** (or **Import .mid…** in the track list), or import keysounds from an osu!mania difficulty via **File → Import mania hitsounds…**. Imported MIDI velocity sets hit volume automatically.
  - **Sustain pedal (CC64):** Imported MIDI preserves sustain pedal events — held notes keep ringing until pedal up (or re-trigger) in both playback and bounce, shown as a thin band under the notes. Toggle **Use sustain pedal** per track in the Track inspector (one Undo step).
  - <kbd>Ctrl</kbd>+<kbd>S</kbd> keeps your keysounds with the difficulty, in every view. **Open keysound project…** copies the tracks of a `.dawsuks` file into it; the file itself does not change, and <kbd>Ctrl</kbd>+<kbd>Z</kbd> brings back the tracks that were there. To share your keysounds, use **File → Save project as…**. If a save cannot keep your keysounds, for example because another dawsu! window changed them, **File → Save keysounds as…** appears and puts yours in a `.dawsuks` file. These files say where the plug-ins and SoundFonts are on your computer, but they do not contain them. On another computer, dawsu! starts only plug-ins that it scanned there, and names the plug-ins and SoundFonts that it did not find. **Scan VST3** in the instrument menu looks for plug-ins again.
- **Track tools, chord check & Chord resolver:**
  - Mute (**M**) or Solo (**S**) tracks, toggle **Ghosts** (notes from audible sibling tracks) and **Object lines**, and use the Inspector's note tools: **Snap to grid**, **Trim overlaps**, **Strum**, **Humanize**, **Sync to objects**, and transpose (`+12`, `+1`, `−1`, `−12`).
  - The footer banner flags notes 1–2 ms off snap, duplicate sounds inside one chord, and **N chords to resolve** where multiple notes land on one osu!standard hit object. Click it to open the **Chord resolver** (**Flatten Chord to 1 Polyphonic Sample (Recommended)** or **Top Note Only**) — avoiding storyboard hitsounds (SB-HS / Ghost Feedback).
- **Bounce & Deduplicate… / Generate `[Keysounds]`:**
  - Set **Velocity buckets**, **Duration step (ms)**, **Flatten chords**, and **Format** (`Ogg Vorbis` or `16-bit WAV`).
  - Click **Render preview** to inspect deduplication savings (`N MIDI notes → M unique samples`) and the `.osz` `10.0 MB` budget gauge, audition individual rendered samples, then click **Commit N Keysounds to [Keysounds] →** (writes a separate `[Keysounds]` difficulty, backing up any existing one first). **Generate [Keysounds]** writes directly without the preview.

### Assign a chord to mania keys

Open the song’s osu!standard or osu!catch difficulty. In **Keysounds**, open **Key assignments & styles** in the Inspector and use **Choose mania reference** to pick the mania difficulty for the same song.

Select the four notes of a chord where two keys land together. In the example below, **2 + 2** followed by **Assign keys** puts C4 and E4 on key 1, and G4 and C5 on key 4. Use **Hear key 1** or **Hear key 4** to check each pair.

<img src="../screenshots/keysound-assignments.png" alt="The Inspector and piano roll show C4 and E4 on key 1 in teal, and G4 and C5 on key 4 in purple." width="100%">

For a strum, select the staggered notes, pick a key under **Strum on** and click **Keep strum**. That key plays all the selected notes with their original spacing.

---

**Next:** Check common questions in the [FAQ →](FAQ.md)
