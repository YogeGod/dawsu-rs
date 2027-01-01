# Shared Base & Export

[← README](../../README.md) &nbsp;|&nbsp; [Setting Up](Setting-Up.md) · [First Project](First-Project.md) · **Shared Base & Export** · [Project Files](Project-Files.md) · [Drums, Stems & Keysounds](Drums-Stems-and-Keysounds.md) · [FAQ](FAQ.md) · [Reporting Bugs](Reporting-Bugs.md)

Once you have hitsounded one difficulty (such as `[Hard]` or `[Hitsounds]`), **dawsu!** gives you two ways to carry those hitsounds cleanly across the rest of your mapset and verify every `.osu` file before writing to disk.

---

## 1. Shared Base Layer (`Map → Shared Base layer…`)

Use the **Shared Base layer** when you want one shared hitsound arrangement across multiple difficulties while keeping per-difficulty adjustments non-destructive.

<p align="center">
<img src="../screenshots/shared-base.png" alt="dawsu! Shared Base layer window" width="100%">
<br>
<sub>Shared Base layer Overview, Rules, and green-line Volume tabs.</sub>
</p>

### Overview tab

- Turn on **Use the Shared Base for this mapset** and click **Capture this difficulty as the Base** to snapshot the open difficulty's hitsound moments.
- Each difficulty row shows live projection counts against the Base as `N matched · N empty · N orphaned` (hover a difficulty tab at the top for the same counts):
  - **matched:** Hits in the Base that land on an object in that difficulty within the match window.
  - **empty:** Objects in that difficulty that do not yet have a hit in the Base.
  - **orphaned:** Hits in the Base where that difficulty has no object (useful for catching extra rhythms from higher difficulties).
- Adjust **Match hits within** (default `5 ms`, up to `50`), optionally tick **Overwrite this difficulty's overrides**, then click **Apply to this difficulty** or **Apply to all difficulties**.
- **Reset overrides** clears manual per-difficulty overrides on the open difficulty; **Clear Shared Base** removes the Shared Base for the mapset.

### Lane rules

Switch to the **Rules** tab and pick a difficulty at the top to add non-destructive rules on top of the Shared Base without modifying other difficulties. Pick the **Rule**, the **Lane**, and its settings, then click **Add rule**:

| Rule | What it does |
| :--- | :--- |
| **Mute lane** | Silences a sample lane across the whole difficulty, or ticks **Only from** to limit it to a `start–end ms` range (e.g., thinning busy cymbals or muting heavy claps on lowdiffs like `[Easy]` / `[Normal]` to avoid overfeedback). |
| **Replace lane** | Swaps one sample lane for another (**With**) across the whole difficulty or a time range. |
| **Add hit** / **Remove hit** | Adds or removes a single hit at a specific time (**At (ms)**, with **Volume** for **Add hit**). |

### Volume curve (green-line only)

Switch to the **Volume** tab to shape section loudness across your song without creating extra mixed `.wav` files (or barcoding your timeline with redundant green lines):

- Until you click a difficulty tab at the top of the **Shared Base layer** window, the curve applies to the whole mapset. Click a difficulty tab to give that difficulty its own curve.
- Click the graph (or set **Volume %** and click **Add point at the playhead**) to add a point. Each point holds its volume until the next one (**Step**) or fades to it (**Ramp**). **Delete** removes a point and **Clear curve** removes them all.
- You can also edit volume curves across difficulties directly in the **Mapset Overview** (<kbd>F2</kbd>) and apply them with **Write volume curves…**.
- On export, dawsu! writes only `[TimingPoints]` green lines — zero extra sample files eating into your `.osz` upload budget.

---

## 2. Export (`Export…`)

Click **Export…** in the top bar (or **File → Export…**) to copy the hitsounds of the open difficulty to the others. The window checks everything again after each change, so there is nothing to refresh. Nothing is written until you press **Export to N difficulties**.

While a [project file](Project-Files.md) is open, **Export…** writes into the difficulties inside the project. **File → Export to osu!…** then brings the saved project to the map in osu!.

<p align="center">
<img src="../screenshots/export-review.png" alt="dawsu! Export window with one difficulty open" width="100%">
<br>
<sub>Every difficulty says how many hits it gets. An open one shows each hit, and why some don't fit.</sub>
</p>

### The difficulties

Each difficulty has one row. The switch on the left includes it or leaves it out, **▶ Listen** plays it as Export would write it, and the text after the name tells what happens:

| The row says | What it means |
| :--- | :--- |
| `✓ all 18 hits` | Every hit is copied. |
| `✓ 200 hits · 1,300 have no object here` | Every hit with an object near it is copied. Normal for an easier difficulty. |
| `16 of 18 hits` | 2 hits don't fit, for example because another green line is too close. Those objects keep the sound the map has now. The rest is exported. |
| `✓ 188 hits · 12 changes of yours kept` | You changed 12 hits in this difficulty since the last export. They stay (see **Your changes stay**). |
| `✓ all 18 hits · replaces the hitsounds it has` | dawsu! knows no export to this difficulty, and it already has hitsounds. Open the row to keep them. You also see this once after an update from an older version. |
| `no hits land here, the nearest object is 12 ms away` | The timing is a bit off. Raise **Match hits within** in Settings. |
| `osu!mania difficulty, not supported` | It is skipped. The others are still exported. |
| `off, keeps its own hitsounds` | You switched it off. |
| `dawsu! made a mistake here, nothing is written` | The check found a mistake (see below). Switch this difficulty off to export the others. |

**New hitsound difficulty** makes a `[Hitsounds]` difficulty with a circle for every hit. Its open row has a switch to also add slider slide, whistle and tick sounds.

### An open row

Click a row to open it:

- The small timeline has the same sounds, in the same order, as the main timeline. A green diamond is copied, a blue one is a change of yours, a yellow one doesn't fit, and a small grey one has no object in this difficulty. Hold the pointer over a hit to see why.
- Zoom and move with the same wheel keys as in the main timeline, or with the bar and the slider below it. Click a hit to move the playhead there.
- Under it, one line for each reason, with a button for the time of each hit that doesn't fit. "and 9 more" shows the next ones.
- **Show file changes** lists the lines of the `.osu` file that Export changes.

### Your changes stay

Export to `[Easy]`, take a clap away there in osu!'s editor or in dawsu!, and export again: the clap stays away. dawsu! remembers what it wrote into each difficulty, so it can tell your changes from its own hits. Everything you did not touch follows the open difficulty.

- This counts for each sound by itself. If you removed the clap of an object and the open difficulty gets a whistle there, the whistle still arrives. A volume, sample set, sample number and slider slide you changed stay too, also when you changed them with a green line.
- One object cannot play every combination. When your change does not go together with the new sounds, the object stays as it is. Hold the pointer over the sound in the list to see that.
- An open row lists your changes, and they are blue diamonds in the small timeline. **Use the export** gives one of them up, **Use the export instead** all of them. Both count until you close the window.
- A new object gets the hits of the open difficulty, and the row says when it had a sound of its own. Where no hit lands, it keeps its whistle, finish, clap or sound file.
- **The first export** to a difficulty with hitsounds replaces them. Click **Keep mine** in its row to keep them, also parts that are quieter or have another sample set than the rest of the difficulty. With **Copy hitsounds** off or **Keep hits without a match** on, the row says what changes instead. An export without hitsounds does not count as the first one. With **Also export to my difficulties** on, Ctrl+S leaves such a difficulty out until you export to it once. An `.osz` or a hitsound-only folder does not count as that, so dawsu! asks again after it. With **Copy hitsounds** off, Ctrl+S leaves it out too, unless you exported to it with **Keep mine**. Use **Export…** to change its volumes.
- While a volume curve is on, the curve sets the volumes and only your sounds stay.
- **Revert mapset to original…** starts over: the next export counts as the first one. It does too when a guest mapper sends a version with other objects. After you rename a difficulty or move the mapset folder, dawsu! still knows your changes, unless you also changed much of it in osu!.

### Only a part of the song

1. Drag left to right on the top strip of the ruler, for example from 1:10 to 1:20.
2. Open **Export…** and pick **Cycle range only** next to **Hits from**. The window shows both times.
3. Check the difficulties and press Export.

- The hit at the left marker is included. The hit at the right marker belongs to the next part. Everything outside keeps its sound, and the song and the maps keep their full length.
- The loop does not have to be on. When the markers are reversed (a skip) or less than 10 ms apart, there is no range to export and the window says so. It never exports the whole song instead.
- Moving a marker starts a new check.
- **New hitsound difficulty**, slider ticks, the Shared Base volume curve and moving old or unused files out work only with **Whole song**.
- If a part cannot be exported without changing a sound outside it, Export says why and leaves the file alone.
- The window opens with **Whole song** every time. Switching back to it restores the choices you had before picking the cycle. Export at every save keeps those choices too. **Silent hitnormals** shows the setting from the Save menu and is locked here because it affects every map.
- If you have only exported sections to a difficulty, you may still see the first-export warning. That gives you the chance to keep sounds in the rest of the map when you export the whole song.

### Where it goes

Pick it on top of the window, under **Where to**. The line above the button says what will be written.

- **My difficulties** writes the other difficulties in your mapset folder and then saves the open one. Each changed file is backed up first, outside the mapset.
- **.osz file** packs the whole mapset into one `.osz` and asks where to put it. Your mapset stays as it is. Switched on are only the difficulties you exported to before, or all of them when a `[Hitsounds]` difficulty is open. A difficulty that is off under **My difficulties** starts off here and in the folder too, and so does one that appears in the mapset folder while the window is open. Is something not saved yet? The window says so and has a **Save now** button. With every difficulty switched off, it packs the mapset as it is saved.
- **Hitsound-only folder** makes a folder of its own with the song, the difficulties and every sample they play, also samples that were already in your mapset. A storyboard file (.osb) comes along only when it plays sounds, without its pictures. Your mapset stays as it is. **Choose folder…** puts that folder inside the one you pick, so you can pick osu!'s Songs folder. A file that is already there with other contents is never overwritten: Export names it and stops.
- **MIDI file** writes the hits of the open difficulty as notes into one `.mid` file, also the ones you have not saved.
- **What gets written** lists every new sample file, the files that are used again, the old dawsu! files that move out, and the size of the map. A sample that would hold only osu!'s default sounds is left out unless you pick **Write the copy** here.

When Export is done the window closes and one message tells what it did, for example `Exported to 2 difficulties. 34 of 36 hits. 2 keep the sound the map had.` If a write fails, the window stays open with the reason and **Try again**. If the check failed, or you changed something since, **Try again** only checks again.

To export at every save, turn on **Also export to my difficulties** in the menu of the arrow next to **Save**.

### Settings

**Settings** at the bottom left opens a panel beside the list. The mapset remembers your choices.

- **Match hits within:** how far a hit may be from an object to be copied onto it (`5 ms`).
- **Copy volumes**, and **Two hits on one object:** combine them, or let the later one win.
- **Sound they get:** what objects without a hit play, either their plain hitnormal or a `Normal`, `Soft` or `Drum` one at a volume you pick. It does nothing while **Keep hits without a match** is on.
- **Mute slider ends (5%):** sets slider ends without a hit to `5%` volume with green lines. Pick the shortest slider, the beat snap, and whether spinner ends count too. Slider ends with a hit are never muted.
- **Silent hitnormals** uses the same switch as the menu next to **Save**. You can [pick the drums](Drums-Stems-and-Keysounds.md#pick-which-hits-get-a-silent-hitnormal) that get a blank hitnormal for this difficulty. A hitnormal you placed yourself stays audible.
- **File type** of the samples dawsu! makes: WAV 16-bit, WAV 32-bit float or OGG. **Convert single sounds too** does the same for sounds that need no mixing.
- **Trim and fix samples:** takes the silence before a sound away, so it plays on time, and makes samples shorter than `25 ms` long enough for the Ranking Criteria.
- **Also use slider ticks:** a hit without an object that falls on a slider tick becomes the sound of that tick, unless it already plays as a timed sample there.
- **Use the Shared Base volume curve:** writes the curve as green lines. Each export can lower the volumes that are in the map again, so export with a curve once. **Also export to my difficulties** waits while this is on and one of the chosen difficulties has a curve.
- **Move old dawsu! files out** and **Move unused samples out:** moves files nothing plays any more to dawsu!'s own folder. They are never deleted. A file that any difficulty, storyboard, other game mode or Undo still needs stays.
- **Allow new sample numbers:** off, Export stops when it needs a sample number the mapset does not have yet.

**More options** at the end has the switches of the old **Copy hitsounds** window. Most maps don't need them, and **Also export to my difficulties** uses them too.

- **Keep hits without a match:** objects without a hit keep the sounds they have. If you take a hit away in the open difficulty later, the others keep it too.
- **Copy hitsounds**, **Copy slider body sounds**, and **Copy sample sets and numbers:** switch off what should stay as it is in the other difficulties.
- **Keep hits at 5%:** objects at `5%` volume stay that quiet.
- **First sample number:** new mixed sounds get numbers from here on.
- **Never create silent hitnormals:** an object that would get one keeps its own sound.
- **Copy storyboard samples:** the timed samples of the open difficulty come along. With **Keep hits without a match** on, timed samples that are already in the other difficulties stay as they are, also their volume. With it off, Export replaces them all, and **Also export to my difficulties** stops and says why.
- **Timed samples at slider ticks** and **Timed samples during slides:** a hit without an object plays as a timed sample there. Both need **Keep hits without a match**, **Copy hitsounds**, and **Copy sample sets and numbers**.
- **Mute slider ends by beat divisor:** pick the beats where a slider end goes to `5%`, with a shortest slider, a sample number and a sample set. It is used instead of **Mute slider ends (5%)**.

### The check before writing

Before anything is written, dawsu! reads its own output back and compares it with what you drew: the `.osu` file is valid, objects and red lines did not move, every hitsound and volume is right, and every sample file exists. A difficulty that fails is marked red, and Export waits until you switch it off.

> [!NOTE]
> **Before you upload:** If you hitsounded in a temporary `[Hitsounds]` difficulty, move its `.osu` out of the mapset folder before submitting (keep a copy if you want to edit hitsounds later) — Mapset Verifier flags leftover hitsound difficulties.

---

## 3. Copy hits into another difficulty

Use this for a few hits instead of a whole export.

1. Select the hits, for example in `[Hitsounds]`, and press <kbd>Ctrl</kbd>+<kbd>C</kbd>.
2. Open another difficulty of the same mapset with the same song.
3. Press <kbd>Ctrl</kbd>+<kbd>V</kbd>. The hits land at the time they had in the song, wherever the playhead is.

- Sounds, the volume of each hit, colors and drum strikes come along. Paste adds hitsounds, never circles or sliders.
- When the same sound is already on a lane at that time, the hit that is there stays.
- A sound that this difficulty cannot play the same way is left out, and dawsu! names it.
- One Undo takes the whole paste back. The difficulty you copied from does not change.
- Inside one difficulty, paste starts at the playhead as before.

---

**Next:** Explore drum kits, AI stem separation, and Keysounding in [Drums, Stems & Keysounds →](Drums-Stems-and-Keysounds.md)
