# dawsu! Timing for Windows

Launch the **dawsu! Timing** shortcut if supplied, or double-click `dawsu-timing.exe`. The app runs separately from the editor. Choose **Try example** to practise on a tempo change. You can copy the example's red lines, but file export needs your own song.

## Start with a song or difficulty

Copy the whole mapset to keep its assets together. Drop the copied `.osu` or audio file (MP3, OGG, WAV or FLAC) into the window. **Open folder** picks the first readable difficulty in filename order.

With no draft, a difficulty starts with its existing red lines. **Use map timing** reloads them. **Use detected** replaces the grid with the suggested beats when available. You can undo either choice.

## Line up two bars

1. Turn on **Click** and play a clear passage. If there’s no grid, tap **T** along with the song and choose **Use tap**, or enter the BPM and choose **Set BPM**. Seek to the downbeat and press **1**.
2. In the stacked rows, drag beat 1 of the first bar onto the drum hit. With no marks yet, this shifts the whole timing section and anchors that beat. Playback stays at the same time. Drag beat 1 of the next bar onto its downbeat to set the tempo between the two anchors. The first anchor stays put, and the adjustment stops at the next mark if there is one.
3. Use **Loop** to repeat the bar. Slow playback or isolate **Bass drum** or **Snare + hats** to hear the attack. Dragging snaps to an attack within 8 ms. **Alt+drag** places the beat exactly and locks it. Unlock it before moving it again.
4. **Move all → Earlier** or **Later** shifts the entire grid, including locked beats. Choose **Whole song** or **From here** for **Half**, **Double**, **3:2**, **2:3** or **Half a beat later**. Use **Set meter** for beats per bar.
5. **Shift+drag** to select a passage. The inspector scrolls to the passage controls. Choose **Make this one red line** or **Fit closer to drums** with an adjustable tolerance. Fitting keeps the beat count. If the count is wrong, compare **Auto** in **Re-time...**. Use **Worst spot** and **Next to check** to review warnings and every fourth bar. Detection can miss changes or count the wrong pulse. Timing checks cannot guarantee ranking.

## Snap to the grid

**Grid snap** starts off. The colored ticks still show quarters of a beat (1/4). Choose a divisor to turn snapping on. Try **1/3** for triplets or **1/6** for six ticks per beat. The setting follows you between songs until you close Timing.

White ticks mark beats, red marks halves, purple marks thirds and sixths, and blue marks quarters. Yellow marks fifths, sevenths, eighths and ninths. Gray marks twelfths and sixteenths. Read each fraction in its simplest form, so 6/12 is a red half.

With snap on, clicks and both ends of a **Shift+drag** selection land on ticks in the overview and stacked rows. Dragging a stacked beat moves the section to a tick and skips mix attacks. **Split** and **Beat 1 is here** use the nearest tick. Hold **Alt** to seek or select freely. **Alt+drag** on a beat still places it exactly and locks it.

## Check a beat up close

Click a beat in the stacked rows to seek exactly to it. Click between beats to seek to that time. The transport clock shows the playback position. **Edit beat** and **Beat detail** use the nearest beat inside the song, which can be just ahead of the clock. The inspector follows the active red line.

Pause and drag the center line in **Beat detail**. Playback stays put. Both modes snap to mix attacks within 8 ms even when Grid snap is on. Choose what moves before dragging.

- **One beat** is the default. Only this beat moves. Timing adjusts the two intervals touching it and resumes the original tempo at the next beat. You need a beat on each side inside the song.
- **Section** works like dragging in the stacked rows. Other beats can move. With no marks, the whole timing section shifts.

The view starts at ±60 ms. Scroll over it to zoom up to 16× (±3.75 ms). Right-click or choose **Reset detail zoom** to return to 1× without changing grid zoom. Zero stays on the beat. At high zoom the line connects recorded samples. Zooming doesn’t add detail to the recording.

The teal marker shows the nearest detected attack within 60 ms in the original mix, even when you’re listening to **Drums**. Negative means early, positive means late. If the hit is outside the zoomed view, the label says which way to look. If a snap falls outside the view, zoom out before dragging or hold **Alt** to place and lock the beat. Press **Esc** to cancel.

Orange highlights low hits, pink highlights midrange hits and pale gold highlights bright attacks. A light edge marks the start. These colors describe the mix and can’t identify an instrument for certain. Use the eye beside the color key to hide or show them.

## Hear and see the drums

Open a song or map, then choose **Drums (AI)...** → **Separate drums**. Timing checks for an installed model. If it needs one, **Download and separate** downloads up to 287 MB to Timing’s own folder. The song stays on your computer. Hide the progress window to keep editing, or open it again to stop separation.

Choose **Drums** to hear the isolated drums and see them in mint in the detailed rows. **Mix** restores the original sound and waveform. **Bass drum** and **Snare + hats** also return to the original mix and filter it. Switching keeps your position, speed, loop and click. The overview always shows the mix.

Switch between **Mix** and **Drums** inside **Re-time** to hear the same passage without changing the scan. **Mix** clears any listening filter. Automatic timing, Re-time, snapping and export use the original mix even while you listen to drums. Choose **dawsu! → Unload isolated drums** to free the drum audio and waveform from memory while keeping the installed model.

## Compare timing methods

In **Re-time** and **Export**, hover over the tempo chart to compare each row’s BPM and meter at the same time.

Choose **Re-time...** to scan the whole song. For one passage, **Shift+drag** first. The first and last beats inside the selection stay fixed. Choose **All sounds**, **Bass drum** or **Snare + hats** to scan again with a different focus. This leaves the playback filter alone.

**Auto** runs S1 again and can change the beat count. **Tight** follows strong hits. **Flexible** also looks for nearby thirds and quarters of a beat. **Steady** spaces beats evenly between fixed beats. The last three keep the current count, or use Auto’s count if there’s no grid.

Compare the red lines and how many distinct hits fall within 5 ms of a beat, half, third or quarter beat. A higher count doesn’t guarantee better timing. Switch between **Hear current** and a method’s **Hear** button to compare clicks over the same loop. **Stop preview** restores the previous transport. Choose a method and press **Apply** to change the grid in one undoable step, or **Cancel** to keep it.

## Keyboard and mouse

| Input | Action |
| --- | --- |
| Space · Left / Right · Up / Down | Play or pause · previous / next beat (tick with Grid snap on) · previous / next bar |
| G · Shift+1 through Shift+9 | Toggle Grid snap · choose 1/1 through 1/9 and enable snap |
| [ · ] | Previous / next divisor, including 1/12 and 1/16 |
| T · 1 | Tap tempo · set beat 1 here |
| N · Enter · L | Next check · confirm beat · lock or unlock beat |
| Wheel · Ctrl+wheel | Scroll bars · zoom around pointer |
| Ctrl+Z · Ctrl+Y or Ctrl+Shift+Z | Undo · redo |
| Ctrl+O · Ctrl+S | Open · preview export |

## Why does osu! time subtract 23 ms?

**Sound minus** converts sound time to map time. A beat at 1,000 ms exports at 977 ms by default. The 23 ms estimate comes from comparing detected beats with existing maps after separate MP3 decoder correction. Adjust it for your map. Playback and the click stay put. To align the click with the drums, move the grid.

## Choose what to export

Press **Ctrl+S** to compare timing with the original. **Hit object starts stay fixed.** The preview counts sliders whose starting tempo changes. Check their duration and tail sounds in the copy.

- **Save as .osu...** creates a new difficulty beside the original, reusing its song, objects and assets. It preserves inherited settings and may extend the first red line backwards by whole bars to cover earlier objects or timing points. Unsafe timing combinations can block the copy. With audio alone, it creates an empty difficulty beside the song.
- **Copy red lines** puts only the shifted timing rows on the clipboard, rounded to whole milliseconds. It leaves out green lines and the copy’s extra leading bars. Avoid replacing a populated `[TimingPoints]` section with these rows.
- **New .osz...** packages the song and one empty osu!standard difficulty, even when you opened a populated map. It requires MP3 or OGG Vorbis. Enter the artist and title before saving.

Original files stay untouched. Choose a new filename for each export.

## Resume a draft

When a restored draft conflicts with the opened difficulty, compare the filename, red-line counts and tempo ranges. **Keep draft** continues with your edits without saving anything. **Use map timing** loads the difficulty’s red lines and can be undone. If a lock prevents the change, review the locked beats first.

Reopen the same source to restore your autosaved timing. Numbered test builds share `%LOCALAPPDATA%\dawsu-timing-test\timing\` across rebuilds. Ordinary builds use `%LOCALAPPDATA%\dawsu-timing\timing\`. Drafts are separate from exported maps.

V1 supports 30–600 BPM and 1–32 beats per bar. Audio must be mono or stereo at 8–192 kHz, up to 30 minutes and 1 GiB. The 768 MiB decoded audio limit can shorten that duration at high sample rates.

## Build just Timing

From the repository root, choose a new or empty output folder for each numbered Windows build.

```powershell
pwsh -NoProfile -File tools/make-test-build.ps1 -TimingOnly -OutDir E:\dev-caches\dawsu-timing-v1
```

Run `dawsu-timing.exe` from that folder. This uses the shared test build counter and skips the editor and helper. The normal editor package is unchanged. For development, run `cargo run -p dawsu-timing-app --bin dawsu-timing --locked`.
