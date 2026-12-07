# Shared Base & Export

[Setting Up](Setting-Up.md) · [First Project](First-Project.md) · [Shared Base & Export](Shared-Base-and-Export.md) · [Drums, Stems & Keysounds](Drums-Stems-and-Keysounds.md) · [FAQ](FAQ.md) · [Reporting Bugs](Reporting-Bugs.md)

Once you have hitsounded one difficulty (such as `[Hard]` or `[Hitsounds]`), **dawsu!** gives you two ways to bring those hitsounds cleanly to the rest of your mapset and verify every `.osu` file before writing to disk.

## 1. Shared Base Layer (`Map → Shared Base layer…`)

Use the **Shared Base layer** when you want one shared hitsound arrangement across multiple difficulties while keeping per-difficulty adjustments non-destructive.

![dawsu! Shared Base layer window](../screenshots/shared-base.png)

### Overview tab

- Turn on **Use the Shared Base for this mapset** and click **Capture this difficulty as the Base** to snapshot the open difficulty's hitsound moments.
- Each difficulty row shows live projection counts against the Base as `N matched · N empty · N orphaned` (hover a difficulty tab at the top for the same counts):
  - **matched:** Hits in the Base that land on an object in that difficulty within the match window.
  - **empty:** Objects in that difficulty that do not yet have a hit in the Base.
  - **orphaned:** Hits in the Base where that difficulty has no object (useful for catching extra rhythms from higher difficulties).
- Adjust **Match within (ms)** (default `5`, at most `50`), optionally tick **Overwrite this difficulty's overrides**, then click **Apply to this difficulty** or **Apply to all difficulties**.
- **Reset overrides** clears manual per-difficulty overrides on the open difficulty; **Clear Shared Base** removes the Shared Base for the mapset.

### Lane rules

Switch to the **Rules** tab and pick a difficulty at the top to add non-destructive rules on top of the Shared Base without modifying other difficulties:

Pick the **Rule**, the **Lane**, and its settings, then click **Add rule**:

- **Mute lane** — silence a sample lane across the whole difficulty, or tick **Only from** to limit it to a `start–end ms` time range (for example, muting heavy claps during a quiet verse on `[Normal]`).
- **Replace lane** — swap one sample lane for another (**With**) across the whole difficulty or a time range.
- **Add hit** / **Remove hit** — add or remove a single hit at a specific time (**At (ms)**, with **Volume** for **Add hit**).

### Volume curve (green-line only)

Switch to the **Volume** tab to shape loudness across your song without creating extra mixed `.wav` files:

- Until you click a difficulty tab at the top of the **Shared Base layer** window, the curve is shared by the whole mapset. Click a difficulty tab to give that difficulty its own curve.
- Click the graph (or set **Volume %** and click **Add point at the playhead**) to add a point. Each point either holds its volume until the next one (**Step**) or ramps to it (**Ramp**). **Delete** removes a point and **Clear curve** removes them all.
- On export, dawsu! writes only `[TimingPoints]` green lines — zero extra sample files are generated for section volume changes.

## 2. Export Review (`Export…`)

Click **Export…** in the top bar (or **File → Export…**) to preview and run multi-difficulty copying, `.osz`/folder export, sample optimization, and verification.

![dawsu! Export review](../screenshots/export-review.png)

### Source & Export Options

- **Match within (ms):** Time window used to match source hits to target objects.
- **Copy volumes / Later moment wins:** Choose whether source volumes carry over and whether later moments replace earlier ones inside the match window.
- **Mix format:** The first dropdown in the format row exports mixed samples as **16-bit WAV**, **32-bit float WAV**, or **OGG Vorbis**.
- **Auto-fix samples:** Trims leading silence and pads samples shorter than `25 ms` to help meet osu! Ranking Criteria.
- **Destination:** The second dropdown in the format row picks where Export writes. The **Write to** card at the top of the review pane repeats the choice with the real folder or backups path.
  - **Into the mapset:** Updates every included difficulty in your mapset folder. Each changed file is backed up first, outside the mapset.
  - **Hitsound-only folder:** Writes a standalone folder (defaulting to the dawsu! exports folder, or **Choose folder…**) containing the song, samples, and hitsound `.osu` files while leaving your original mapset completely untouched.
    Existing files with identical bytes are reused. If a file with the same name differs, Export shows its name before writing anything. If a write fails after export starts, completed files stay in the folder. Resolve the error and press **Export** again while the preview is current.
- **Mute unmatched slider ends:** Automatically sets unmatched slider ends to `5%` volume when enabled. Configure **Min length** (in beats), the beat snap dropdown (such as **Any beat**, **Off-beat (not 1/1)**, or **1/2 beats**), **Spinner ends**, and **Only unmatched ends**. Slider ends that already match a hitsound are never muted.
- **Fallback:** Optionally assign `Normal`, `Soft`, or `Drum` (default **Off**) at a chosen `%` volume to target objects that did not match any source hit.
- **Advanced output options:** Configure **Single samples** (`Keep as they are` vs `Match the mix format`), **Addition-only normal** (`The difficulty's`, `The additions' set`, `Skin normal`, `Skin soft`, `Skin drum`, or `Silent`), **Slider ticks** (`Ignore unmatched ticks` vs `Render them as slider ticks`), **Allow new custom indexes**, **Archive stale dawsu! mixes**, **Archive unused mapper samples (backed up)**, and **Apply volume envelope** (writes the Shared Base volume curve).

### Target Cards, `.osu` Diffs & Pre-Write Read-Back Check

- Toggle any target difficulty on or off (`Base` hitsound difficulty and each copy target).
- Click **▶ Listen** on any target card to audition how that difficulty will sound before writing a single file.
- Inspect the 36-bin coverage strip (`N matched`, `N unmatched`, `N% covered`) and click **Diff +N / -M** to expand a section-by-section line diff of the exact `.osu` changes (cards with no text edits show **No .osu changes** or **Line endings only**).
- Expand **Unused files dry-run** at the bottom to preview which stale dawsu!-created sample files can be cleaned up safely.
- **Before you upload:** If you hitsounded in a temporary `[Hitsounds]` difficulty, keep it out of the upload. Move its `.osu` out of the mapset folder (keep a copy if you want to edit hitsounds later) before you submit. Mapset Verifier flags a leftover hitsound difficulty.
- **Pre-write read-back check (`✓ Verified` / `✕ Check failed`):** Before any write runs, dawsu! reads the compiled output back and runs four checks: **Valid .osu file**, **Hit objects & red lines**, **Hitsounds & volumes**, and **Sample files**. If any check fails, the sidebar displays **Read-back check failed — Export blocked** and refuses to write broken output to disk.

---

**Next:** Explore drum kits, AI stem separation, and Keysounding in [Drums, Stems & Keysounds](Drums-Stems-and-Keysounds.md).
