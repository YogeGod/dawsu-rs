# Shared Base & Export

[← README](../../README.md) &nbsp;|&nbsp; [Setting Up](Setting-Up.md) · [First Project](First-Project.md) · **Shared Base & Export** · [Drums, Stems & Keysounds](Drums-Stems-and-Keysounds.md) · [FAQ](FAQ.md) · [Reporting Bugs](Reporting-Bugs.md)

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
- Adjust **Match within (ms)** (default `5`, up to `50`), optionally tick **Overwrite this difficulty's overrides**, then click **Apply to this difficulty** or **Apply to all difficulties**.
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

## 2. Export Review (`Export…`)

Click **Export…** in the top bar (or **File → Export…**) to preview and run multi-difficulty copying, folder export, sample fixes, cleanup, and pre-write verification.

<p align="center">
<img src="../screenshots/export-review.png" alt="dawsu! Export review" width="100%">
<br>
<sub>Per-difficulty match coverage, Listen playback, line-by-line <code>.osu</code> diffs, and pre-write read-back checks.</sub>
</p>

### Source & Export Options

- **Match within (ms):** Time window used to match source hits to target objects.
- **Copy volumes / Later moment wins:** Choose whether source volumes carry over and whether later moments replace earlier ones inside the match window.
- **Mix format:** Exports mixed samples as **16-bit WAV**, **32-bit float WAV**, or **OGG Vorbis**.
- **Auto-fix samples & Mapset Verifier checks:** **Auto-fix samples** trims leading silence (so hits don't eat into tight OD windows) and pads samples shorter than `25 ms`; Export also flags MP3 hitsounds and sample rates above `48 kHz`.
- **Destination:** Picks where Export writes (**Write to** on the right shows the real target or backup path):
  - **Into the mapset:** Updates every included difficulty in your mapset folder. Each changed file is backed up first, outside the mapset.
  - **Hitsound-only folder:** Writes a standalone folder (defaulting to the dawsu! exports folder, or **Choose folder…**) containing the song, samples, and hitsound `.osu` files while leaving your original mapset completely untouched. Existing files with identical bytes are reused; if a same-named file differs, Export names it before writing. If a write fails mid-export, completed files stay in the folder — resolve the error and press **Export** again while the preview is current.
- **Mute unmatched slider ends (5% green lines):** Automatically places `5%` volume green lines on unmatched slider ends when enabled. Configure **Min length** (in beats), beat snap (**Any beat**, **Off-beat (not 1/1)**, **1/2 beats**, etc.), **Spinner ends**, and **Only unmatched ends**. Slider ends that already match a hitsound are never muted.
- **Fallback:** Optionally assign `Normal`, `Soft`, or `Drum` (default **Off**) at a chosen `%` volume to target objects that did not match any source hit.
- **Hits without a hitnormal:** What plays under a hit that has only a whistle, finish or clap. **Silent** puts a blank hitnormal next to your custom sound, so osu! plays that sound alone and dawsu! does not have to mix it. This follows **Silent hitnormals**, the switch in the menu of the arrow next to **Save**. Turn that switch off to pick something else here: `The difficulty's`, `The additions' set`, `Skin normal`, `Skin soft` or `Skin drum`. The mapset remembers your pick.
- **Advanced output options:** Configure **Single samples** (`Keep as they are` vs `Match the mix format`), **Slider ticks** (`Ignore unmatched ticks` vs `Render them as slider ticks`), **Allow new custom indexes**, **Archive stale dawsu! mixes**, **Archive unused mapper samples (backed up)**, and **Apply volume envelope** (writes the Shared Base volume curve).

### Target Difficulties, Reviews & Pre-Write Read-Back Check

- **Target rows:** Toggle any difficulty on or off (`Base` hitsound difficulty and each copy target), click **▶ Listen** to hear how it will sound before writing a single file, inspect the coverage bar (`N matched`, `N unmatched`, `N% covered`), and click **Diff +N / -M** for a section-by-section line diff of the exact `.osu` changes (diffs with no text edits show **No .osu changes** or **Line endings only**).
- **Hits that don't fit:** Sometimes osu! has no room for a hit, for example when a green line 1 ms before it cannot be moved. That hit keeps the sound the map has now and the rest is exported. The footer says how many there are, **Show times** lists each one with its time and the reason, and the difficulty's row shows `N don't fit`.
- **Skipped difficulties:** A difficulty that dawsu! cannot write, such as osu!mania, is skipped with the reason in its row. The others are still exported.
- **Default-sound copies review:** If any exported file would contain only osu!'s default sounds (including filename samples and rendered slider ticks), Export lists it first and defaults to **Leave it out** unless you pick **Write the copy**.
- **Unused files dry-run & safe archiving:** Expand **Unused files dry-run** to preview stale dawsu! mixes (and, if ticked, your unused samples) before moving them to dawsu!'s removed-samples folder outside the mapset — never deleted. Export skips anything still referenced by any difficulty, storyboard, other game mode, sibling project, or undo history, and refuses cleanup if another dawsu! window has the map open.
- **Pre-write read-back check (`✓ Verified` / `✕ Check failed`):** Before any write runs, dawsu! reads the compiled output back and runs four checks — **Valid .osu file**, **Hit objects & red lines**, **Hitsounds & volumes**, and **Sample files**. If any check fails, the sidebar shows **Read-back check failed — Export blocked** and refuses to write broken output to disk.

> [!NOTE]
> **Before you upload:** If you hitsounded in a temporary `[Hitsounds]` difficulty, move its `.osu` out of the mapset folder before submitting (keep a copy if you want to edit hitsounds later) — Mapset Verifier flags leftover hitsound difficulties.

---

**Next:** Explore drum kits, AI stem separation, and Keysounding in [Drums, Stems & Keysounds →](Drums-Stems-and-Keysounds.md)
