# First Project

[← README](../../README.md) &nbsp;|&nbsp; [Setting Up](Setting-Up.md) · [Guided Tour](Guided-Tour.md) · **First Project** · [Shared Base & Export](Shared-Base-and-Export.md) · [Project Files](Project-Files.md) · [Drums, Stems & Keysounds](Drums-Stems-and-Keysounds.md) · [FAQ](FAQ.md) · [Reporting Bugs](Reporting-Bugs.md)

This walkthrough takes you through a complete hitsounding session in **dawsu!**, from opening a mapset to balancing volumes, auditing your spread, and saving safely.

---

## 1. Open the Practice Mapset or Your Own Map

1. Launch **dawsu!**.
2. To experiment with zero risk, click **Open practice map** at the top of the start screen. This opens a temporary two-difficulty sandbox (`dawsu! Studio - dawsu! Demo Track [Hard]` and `[Normal]`) with a backing song and three samples (`drum-hitnormal.wav`, `drum-hitclap.wav`, `soft-hitwhistle.wav`) — it never touches your real maps, recent list, or backups.
3. To work on your own mapset instead:
   - Click a song on the start screen to see its difficulties and how far it is hitsounded, then click a difficulty or **Open mapset**. You can also drop a `.osu`, `.osz`, or mapset folder anywhere onto the window, or use **Open file…** / **Open from osu!** at the top.
   - Choose one of the four ways to open it:

| Option | Starting state |
| :--- | :--- |
| **Custom samples only** *(new `[Hitsounds]` diff)* | Starts blank with `0` lanes so you only see the `.wav` files you add or drop in. |
| **12 osu! default lanes** *(new `[Hitsounds]` diff)* | Starts blank with osu!'s 12 default skin sounds pre-organized in Drum Map order. |
| **Drum VST3 kit** *(new `[Hitsounds]` diff)* | Starts a blank `[Hitsounds]` diff ready for a drum plugin and auto-builds the full kit map. |
| **Or edit a difficulty directly** | Opens an existing osu!standard difficulty with **Objects** snap and its existing sample lanes. |

The first three options create a new `.osu` file in the mapset folder as soon as you click one. The line above them shows the name and folder.

4. On your first map, finish the three-step introduction. You'll land in **Overview** with your difficulty selected.
5. The first time you open your own mapset, choose **Create project…** to work in a [project file](Project-Files.md), or **Continue without project** to edit the map directly. You can still use **File → Save project as…** later.
6. Click **Open in editor** or press <kbd>Enter</kbd> to edit the selected difficulty. If you picked Aleph-1, that opens Aleph-1.

To remove a difficulty that dawsu! created, right-click its tab and choose **Delete difficulty…**. In a narrow window use **Switch difficulty**. Check the filename and backup location before confirming. dawsu! keeps the last difficulty and refuses to delete a file it cannot verify. In a project, save to keep the removal. Copies in osu! stay where they are.

**Continue** takes you back to where you stopped. If that was in another difficulty, the button shows its name.

> [!TIP]
> Need a quick refresher on every button and panel? Read the [24-Step Guided Tour](Guided-Tour.md) or the [32-Step Extended Deep-Dive Tour](Extended-Tour.md), or open **Help → Quick start tour** / **Help → Extended deep-dive tour** anytime. Both tours are optional.

---

## 2. Navigate the Timeline & Listen

<p align="center">
<img src="../screenshots/timeline-editor.png" alt="dawsu! hitsound timeline editor" width="100%">
<br>
<sub>Song waveform and gameplay objects above, grouped sample lanes in the middle, and the Volume / Mixer panel underneath.</sub>
</p>

- **Play, seek & cycle:** Press <kbd>Space</kbd> to play or pause, click the timeline ruler to move the playhead, or drag across the upper ruler to set a **Cycle Region** (drag forward to loop, drag backwards to skip a range, click inside to toggle).
- **Zoom & lane height:** Use <kbd>G</kbd> / <kbd>H</kbd>, <kbd>Ctrl</kbd>+wheel, or the bottom-right zoom controls (**−**, slider, **+**, **Fit**). Drag the **Lane height** slider on the lanes' right edge to resize rows.
- **Slow down tricky passages:** Use the bottom-left speed buttons (**25%**, **50%**, **75%**, **100%**, **125%**, **150%**) to slow down or speed up playback. Keep **Pitch** on to preserve the song's original pitch.
- **Object lines & Map preview:** The `Song · objects` row shows the song waveform with circles, sliders, and spinners directly over your lanes. In the left Inspector, **Map Preview** renders the beatmap in sync with the playhead (toggle via **View → Map preview** or pop it out with **Open in its own window**). In an osu!catch difficulty the fruits, droplets and bananas fall, and light up when their hitsound plays.
- **Isolate drums while listening:** Click **+ Stem** on the `Song · objects` row (or **Playback → Separate drums (AI)…**) to generate a local CPU drum stem, then press <kbd>T</kbd> anytime to flip between the full song and isolated drums.
- Hover over a lane name, its timeline row or its hits in **Objects overview** to highlight the same lane across the editor. Your selection stays put.
- Drag the top edge of **Objects overview** up to see more lanes with hits, or down to hide the lanes that come in later. The object markers stay visible. dawsu! remembers the height when you quit. Double-click the edge to reset it.
- Drag across **Objects overview** at the bottom to jump anywhere in the song. The **Snap** slider steps through `1/1`, `1/2`, `1/3`, `1/4`, `1/6`, `1/8`, `1/12` and `1/16`. Click **Triplets** beside the slider (a bracketed **3** in narrow windows) for `1/6`, then click again for `1/4`. Open the `▾` menu for **Grid**, **Grid relative**, **Objects** or a custom divisor up to `64` on either side, such as `1/5`, `1/7` or `2/1`. **Objects** snaps directly to hit objects.

---

## 3. Place, Tap & Edit Hitsounds

Every sample file in your mapset appears as a timeline lane grouped under `Normal set`, `Soft set`, and `Drum set`:

- **Draw hits:** Pick **Draw** (<kbd>3</kbd> in DAW-like keys, <kbd>2</kbd> in osu! editor controls, or hold <kbd>Alt</kbd> while using **Select**) and click or drag across a lane to snap hits onto the grid or objects.
- **More tools (`▾`):** Switch among **Select**, **Draw**, **Erase**, **Mute**, **Grab**, **Range**, and **Ramp**.
- **Tap hits live:** Arm **Playback → Tap record (A–;)** (or the round Record button in the transport bar), press <kbd>Space</kbd> to play, and tap <kbd>A</kbd>–<kbd>L</kbd> to hit visible lanes 1–9 (<kbd>;</kbd> taps lane 10). Click Record again to commit the take as a single <kbd>Ctrl</kbd>+<kbd>Z</kbd> Undo step.
- **Saved hits:** Save the sounds of one hit with **Edit → Save hit for reuse…**, drop them elsewhere with **Edit → Place saved hit…**, and inspect or adjust placed ones via **Edit → Saved hit placement…**.
- **Manage lanes & samples:**
  - Open **View → Side Panel** and choose **Media**, or click **Media** on narrow screens. Browse the **Mapset Folder** or your **Hitsound Library**. Click a sample to preview it. Use **Assign to** followed by the lane name to replace that lane’s sample, or **Add lane** to create a new lane. You can also drag a sample onto a lane.
  - Select a parent folder in the sample browser, click **New folder**, enter a name and click **Create folder**. The browser opens the new folder so you can create another inside it. Saving a project keeps empty folders in its mapset.
  - Select multiple lanes with Click, <kbd>Ctrl</kbd>+click, or <kbd>Shift</kbd>+click to mute, solo, color, or remove them together.
  - Right-click any lane header (or press <kbd>Shift</kbd>+<kbd>F10</kbd>) to **Rename…**, **Replace sample…**, set **Lane color…**, **Add numbered layer**, **Clone as next numbered variant**, **Alternate selected hits with next lane**, or **Delete lane…**.
  - Filter to only lanes with hits via **View → Used lanes only**, or collapse numbered variations under their base lane with **View → Collapse sample layers**.

> [!TIP]
> **Keep your hitsounds skin-safe.** Many players enable *Ignore beatmap hitsounds*, so their skin plays instead of your custom samples. Toggle **Playback → Skin sounds only** to preview what they'll hear (a yellow sign shows while it is on; click it to go back): keep whistle for melody/vocals rather than kicks, put kicks on hitnormal or clap, snares on clap, and cymbals on finish, and leave default hitnormals intact unless you intend to replace them.

---

## 4. Balance Volumes & Refine Selections

- **Volume lane:** Drag bars up or down in the **Volume** tab below the timeline (**View → Volume and Mixer**) to set per-hit loudness, or pick the **Ramp** tool, choose a curve shape (**Linear**, **Ease in**, **Ease out**, **S-curve**), and drag a smooth fade across hits.
- **Mixer:** Switch the bottom tab from **Volume** to **Mixer** for per-lane **M** (Mute), **S** (Solo), **FX** (VST3 inserts), **`e`** (open the **Sample Editor** for that lane), gain faders (type exact dB values or <kbd>Shift</kbd>+click to reset), and live peak meters alongside the **Song**, **Hitsounds**, and **Master output** buses.
- **Sample Editor:** Click **`e`** on any Mixer lane (or right-click a lane / open **Sample & Routing → Edit sample…**) to shape samples non-destructively with independent **VST3 FX Inserts**, a Cubase-style **Channel Strip** (Pitch & Stretch, Env Shaper, Compressor, Output & Limiter), an interactive **4-Band Parametric EQ** with `PRE` HP/LP cut filters, **Fades & Trim**, **Layer B** layering, and a bottom **Waveform** analyser — then **Bounce & Replace lane**, **Bounce to new lane**, or **Save WAV copy**.
- **Selection Inspector & modding timestamps:** Select one or more hits to adjust **Start** time, **Vol**, sample set (`Normal | Soft | Drum`), additions (`W | F | C`), and **Slider body sounds** (**Slide & tick set**, **Whistle on slide**, **Whistle set**, **Body volume**). Click the selection readout in the top bar anytime to copy an osu! modding timestamp with combo numbers like `00:42:123 (1,2) -`.
- **Edit tools:** Use **Edit → Quantize…**, **Repeat…**, **Edit range…**, and **Scale by volume…**. Keep **Protect hitnormals from deletion** on to avoid accidentally erasing base hitnormals.

---

## 5. Save Safely & Move Across Difficulties

- **Byte-identical saves:** Press <kbd>Ctrl</kbd>+<kbd>S</kbd> (**File → Save**) anytime. **dawsu!** rewrites only what you edited, leaves every other line byte-identical, and stores backups outside your mapset folder in `%LOCALAPPDATA%\dawsu-rs`.
- The arrow next to **Save** opens **Silent hitnormals**. By default, a custom whistle, finish or clap you draw without a hitnormal plays alone in osu!. To narrow this down to [specific drums](Drums-Stems-and-Keysounds.md#pick-which-hits-get-a-silent-hitnormal), open **Drum Map Setup → Drum sound defaults… → Silent hitnormals**.
- **Save and export in one go:** Turn on **Also export to my difficulties** in the same menu. <kbd>Ctrl</kbd>+<kbd>S</kbd> then also writes the other difficulties of the mapset, with your last choices in **Export**, and backs up each file it changes. The switch is kept per mapset difficulty and is off until you turn it on. It waits while **Use the Shared Base volume curve** is on in **Export** and one of the chosen difficulties has a curve, because every export with a curve can lower the volumes again. To use it, turn that option off, or clear those curves in **Shared Base**.
- **Full mapset rollback:** To restore an entire mapset to how it was when dawsu! first opened it, use **File → Backups & Revert → Revert mapset to original…** (and **Undo revert** in the same menu if you change your mind). A map that you uploaded since then keeps its ids.
- **Switch difficulties & Mapset Overview (<kbd>F2</kbd>):** Switch diffs via the **Base & Difficulty** strip above the timeline, or press <kbd>F2</kbd> (**View → Overview**) to see every difficulty under the song, with its hitsounds as diamonds in the color of their volume. Click a row to unfold its lanes, click its speaker to listen, and double-click it (or press <kbd>Enter</kbd>) to open it in the editor.

---

**Next:** Project your hitsounds across all difficulties and verify your export in [Shared Base & Export →](Shared-Base-and-Export.md)
