# dawsu! Timing for Windows

Launch the **dawsu! Timing** shortcut if supplied, or double-click `dawsu-timing.exe`. The app runs separately from the editor. Choose **Try example** to practise on a tempo change. You can copy the example's red lines, but file export needs your own song.

## Start with a song or difficulty

Copy the whole mapset to keep its assets together. Drop the copied `.osu` or audio file (MP3, OGG, WAV or FLAC) into the window. **Open folder** picks the first readable difficulty in filename order.

With no draft, a difficulty starts with its existing red lines. In the inspector, **Use map timing** reloads them when no local pattern is active. **Use detected** replaces the grid with the suggested beats when available. You can undo either choice.

## Line up two bars

1. Turn on **Click** and play a clear passage. If there’s no grid, tap **T** along with the song and choose **Use tap**, or enter the BPM and choose **Set BPM**. Seek to the downbeat and press **1**.
2. In the stacked rows, drag beat 1 of the first bar onto the drum hit. With no marks yet, this shifts the whole timing section and anchors that beat. Playback stays at the same time. Drag beat 1 of the next bar onto its downbeat to set the tempo between the two anchors. The first anchor stays put, and the adjustment stops at the next mark if there is one.
3. Use **Loop** to repeat the bar. Choose **25%**, **50%**, **75%** or **100%** under **Speed** at the bottom. Filter the mix with **Bass drum** or **Snare + hats**. With Grid snap off, dragging snaps to a mix attack within 8 ms. **Alt+drag** places the beat exactly and locks it. Unlock it before moving it again.
4. **Move all → Earlier** or **Later** shifts the entire grid, including locked beats and local signature changes. Choose **Whole song** or **From here** for **Half**, **Double**, **3:2**, **2:3** or **Half a beat later**. **Set meter** changes the map’s beats per bar in /4.
5. **Shift+drag** to select a passage. The inspector scrolls to the passage controls. Choose **Make this one red line** or **Fit closer to drums** with an adjustable tolerance. Fitting keeps the beat count. If the count is wrong, compare **Auto** in **Re-time...**. Detection can miss changes or count the wrong pulse. Timing checks cannot guarantee ranking.

**Next to check** steps through flags and routine checks. **Check the count** is a reminder to count along every fourth map bar. Flags point to possible timing issues. **Attack 6.0 ms early** means the nearest detected attack in the original mix falls 6 ms before the downbeat. **Late** means it falls after. Between two offset flags, **Worst spot** picks the stronger attack as a clearer cue, even if its offset is smaller.

## Snap to the grid

**Grid snap** starts off. The toolbar still shows **1/4** and the rows show four divisions per map beat. Click the fraction beside **Grid snap** to choose a division and enable snapping. Try **1/3** for triplets or **1/6** for six ticks per beat. The setting follows you between songs until you close Timing.

White ticks mark beats, red marks halves, purple marks thirds and sixths, and blue marks quarters. Yellow marks fifths, sevenths, eighths and ninths. Gray marks twelfths and sixteenths. Read each fraction in its simplest form, so 6/12 is a red half.

With snap on, clicks and both ends of a **Shift+drag** selection land on ticks in the overview and stacked rows. Dragging a stacked beat snaps to a tick instead of a mix attack. Hold **Alt** to seek or select freely.

**Split** and **Beat 1 is here** use the nearest tick with snap on. Hover over **Split** to check the exact time. Splitting between beats can add a red line on the preceding beat and shift later beats until the next timing section. With snap off, **Split** uses the nearest map beat even if you seek between beats.

## Check a beat up close

With snap off, click a stacked beat to seek exactly to it or click between beats to seek freely. The transport clock shows the playback position. **Edit beat** and **Beat detail** use the nearest map beat inside the song, which can be just ahead of the clock. The inspector follows the active red line.

Drag the top divider of **Beat detail** up or down to resize it, or click **Expand beat detail** beside **Reset detail zoom**. Click **Collapse beat detail** to return to the previous height. Resizing leaves gain and timing unchanged.

Pause and drag the center line in **Beat detail**. Both modes snap to mix attacks within 8 ms even when Grid snap is on. Choose what moves before dragging.

- **One beat** is the default. Timing adjusts only the two intervals touching this beat and resumes the original tempo at the next beat. You need a playable beat on each side. If paused within 1 ms of the beat, the playhead follows it. Undo and redo follow it while you stay on that beat.
- **Section** moves other beats like a stacked drag. With no marks, the whole timing section shifts. The playhead stays put.

Zero stays on the beat. The view spans ±60 ms at 1× and ±3.75 ms at 16×. At high zoom the line connects recorded samples. Zooming doesn’t add detail to the recording.

The teal marker shows the nearest detected attack within 60 ms in the original mix, even when you’re listening to **Drums**. Negative means early, positive means late. If the hit is outside the zoomed view, the label says which way to look. If a snap falls outside the view, zoom out before dragging or hold **Alt** to place and lock the beat. Press **Esc** to cancel.

**Attack colors** describe the original mix. Orange marks bass-heavy hits, pink marks midrange hits and pale gold marks bright attacks. A light edge marks the start. Brighter colors mean stronger hits. They can’t identify an instrument for certain. Use the eye beside the color key to toggle them.

## Zoom a waveform

Open **Waveform zoom** beside **Follow**. Each view has its own **Time** and **Amplitude** controls. **Song overview** goes up to 64×, **Stacked bars** and **Beat detail** to 16×. Amplitude ranges from 0.25× to 16× without changing playback volume. **Bar height** sets rows to 28, 42, 56 or 84 px.

At high zoom, a stacked row can cross a barline. A label like **12–13** spans both bars, and **13** marks the new downbeat. Rows use local bar numbers when a pattern is active and map bar numbers otherwise.

Point at the view you want to adjust. Keyboard zoom defaults to Stacked bars when the pointer is outside the waveforms.

| Input | Action |
| --- | --- |
| Wheel | Scroll bars, pan a zoomed overview or zoom Beat detail |
| Alt+wheel or Ctrl+wheel · Ctrl+Left / Right | Zoom time · zoom out / in |
| Shift+wheel · Ctrl+Down / Up | Scale amplitude · decrease / increase |
| Ctrl+0 | Reset both axes of one view |

Right-click **Beat detail** or choose **Reset detail zoom** to reset just that view. Resetting **Stacked bars** also restores row height and centers the playhead. Choose **Follow** to resume following after scrolling without resetting zoom.

## Count local bars and paint the click

Press **M** to open **Pattern**, or choose **Accents** in the inspector. Local bars control the row layout, bar stepping, loop and metronome. The dawsu! diamonds above the grid show the click pattern. The map beats, BPM and snap divisions stay unchanged.

To practise, open the **Try 7-8** shortcut if supplied. Press **M**, choose **7/8** and **2+2+3**, then **Preview**. The guides separate the steps into groups of two, two and three. Listen for accents on steps 1, 3 and 5. Choose **Apply**, then press **Ctrl+S** to compare export grids.

1. Choose **Whole song** to set the starting pattern and keep later changes. **From here** starts a section at the nearest map beat, or the nearest tick with Grid snap on. Each section lasts until the next change. Select a time in the list to edit it or choose **Remove change**. **Reset to map** followed by **Clear all changes** removes all local patterns.
2. Set **Beats** from 1 to 32 and choose **/4**, **/8**, **/16** or **/32**. The top number counts notes per bar. The bottom number gives their length. At 120 BPM a quarter note lasts 500 ms, so **7/8** counts seven 250 ms eighth notes in a 1,750 ms bar.
3. **Clicks** sets evenly spaced steps independently of the bar length, up to 32 per bar and no faster than one per 32nd note. Drag up or down to set a level and across to paint several steps. A hollow diamond with a dash means that step is muted. Left / Right selects a step. Keys **0–4** set **Mute**, **Soft**, **Normal**, **Accent** or **Strong**. **Even** sets every step to Normal. **Reset pattern** restores one click per written note with a strong first click.

Timing supports up to 4,096 local changes at least 1 ms apart.

### Choose the click sounds

Press **Shift+M** or choose **Click sounds** beside **Click**. Pick one of 15 sets, starting with **Classic**, or mix sounds across **Strong**, **Accent**, **Normal** and **Soft**. Adjust each level’s pitch by up to 12 semitones either way and its volume from 0 to 100%. Use the audition button on a row to hear that sound alone while paused.

On either tab, choose **Preview** or press **P** to loop the first bar of the song (**Whole song**) or the selected section (**From here**). This can be away from the playhead. The proposed clicks play louder over the song. **Stop preview** returns you to your previous position and restores playback and your usual click settings. **Apply** saves the pattern and sounds together in the song’s local draft as one undoable edit. **Esc** cancels. Accents and click sounds never become osu! hitsounds.

If a dense passage hides quiet notes, turn on **Click only** for **Preview** on either tab. Use **Normal** for essential subdivisions.

## Hear and see the drums

Open a song or map, then choose **Drums (AI)...** → **Separate drums**. Timing checks for an installed model. If it needs one, **Download and separate** downloads up to 287 MB to Timing’s own folder. The song stays on your computer. Hide the progress window to keep editing, or open it again to stop separation.

Choose **Drums** to hear the isolated drums and see them in mint in the detailed rows. **Mix** restores the original sound and waveform. **Bass drum** and **Snare + hats** also return to the original mix and filter it. Switching keeps your position, speed, loop and click. The overview always shows the mix.

Switch between **Mix** and **Drums** inside **Re-time** to hear the same passage without changing the scan. **Mix** clears any listening filter. Automatic timing, Re-time, snapping and export use the original mix even while you listen to drums. Choose **dawsu! → Unload isolated drums** to free the drum audio and waveform from memory while keeping the installed model.

## Compare timing methods

In **Re-time** and **Export**, hover over the tempo chart to compare each row’s BPM and meter at the same time.

Choose **Re-time...** to scan the whole song. For one passage, **Shift+drag** first. The first and last beats inside the selection stay fixed. Choose **All sounds**, **Bass drum** or **Snare + hats** to scan again with a different focus. Each filter runs its own attack scan, so it can find more hits than **All sounds**. The playback filter stays unchanged.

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
| Ctrl+Z · Ctrl+Y or Ctrl+Shift+Z | Undo · redo |
| Ctrl+O · Ctrl+S | Open · preview export |

## Why does osu! time subtract 23 ms?

**Sound minus** converts sound time to map time. A beat at 1,000 ms exports at 977 ms by default. The 23 ms estimate comes from comparing detected beats with existing maps after separate MP3 decoder correction. Adjust it for your map. Playback and the click stay put. To align the click with the drums, move the grid.

## Choose what to export

Press **Ctrl+S** to compare timing with the original. **Hit object starts stay fixed.** The preview counts sliders whose starting tempo changes. Check their duration and tail sounds in the copy. Leave **Difficulty** blank for an automatic name or enter a new name.

With a local signature, choose an **Export grid**. The choice affects the files and **Copy red lines** inside Export. The toolbar’s **Copy red lines** always uses the edited map grid.

- **Keep map timing** is the default. It leaves out local signatures.
- **Match bars** keeps the local barlines by counting each written note as one osu! beat. /4 keeps the BPM, /8 doubles it, /16 multiplies it by four and /32 by eight. For example, 7/8 at 120 BPM becomes seven beats per bar at 240 BPM.
- **3/4 + 4/4** appears for 7/8. It keeps the BPM and replaces each pair of 7/8 bars with a 3/4 bar followed by a 4/4 bar. **The middle barline comes half a map beat early.** At 120 BPM it falls at 1,500 ms instead of 1,750 ms. Both pairs last 3,500 ms. A change or song end can cut the last bar short. Other local signatures use **Match bars**.

Conversion requires 30–600 BPM, at most 50,000 red lines and at least 1 ms between them. For /32, 75 BPM already converts to 600 BPM. If conversion fails, choose another grid or adjust the timing.

### Save or copy

- **Save as .osu...** creates a new difficulty beside the original, reusing its song, objects and assets. It preserves inherited settings and may extend the first red line backwards by whole bars to cover earlier objects or timing points. Unsafe timing combinations can block the copy. With audio alone, it creates an empty difficulty beside the song.
- **Copy red lines** puts only the shifted timing rows on the clipboard, rounded to whole milliseconds. It leaves out green lines and the copy’s extra leading bars. Avoid replacing a populated `[TimingPoints]` section with these rows.
- **New .osz...** packages the song and one empty osu!standard difficulty, even when you opened a populated map. It requires MP3 or OGG Vorbis. Enter the artist and title before saving.

Original files stay untouched. Choose a new filename for each export.

## Resume a draft

If you opened the same audio on its own, a new map can reuse the click sounds from that song’s draft. This requires identical audio file contents and no existing folder or difficulty draft. No other song settings carry over. Existing map drafts take precedence, even if you reset the sounds to **Classic**. Timing never embeds click sounds in exported files.

When **Your draft differs from this map** appears, compare the filename, red-line counts and tempo ranges. **Keep draft** keeps your timing, locks and clicks without saving anything. With no local pattern, **Use timing from map** loads the difficulty’s red lines. Locked beats stay in place and may add red lines.

With a local pattern, compare the two meters. **Use map + meter** (**Map + meter** in the inspector) loads the map’s timing and meter and clears local signatures and clicks in one undoable step. This avoids doubling the BPM again when you reopen a **Match bars** copy already at 240 BPM. When map timing conflicts with the song folder’s local pattern, Timing saves subsequent edits to that difficulty separately so the original 120 BPM draft keeps its 7/8 pattern.

Reopen the same source to restore your autosaved timing. Numbered test builds share `%LOCALAPPDATA%\dawsu-timing-test\timing\` across rebuilds. Ordinary builds use `%LOCALAPPDATA%\dawsu-timing\timing\`. Drafts are separate from exported maps.

V1 supports 30–600 BPM and 1–32 beats per bar. Audio must be mono or stereo at 8–192 kHz, up to 30 minutes and 1 GiB. The 768 MiB decoded audio limit can shorten that duration at high sample rates.

## Build just Timing

From the repository root, choose a new or empty output folder for each numbered Windows build.

```powershell
pwsh -NoProfile -File tools/make-test-build.ps1 -TimingOnly -OutDir E:\dev-caches\dawsu-timing-v1
```

Run `dawsu-timing.exe` from that folder. This uses the shared test build counter and skips the editor and helper. The normal editor package is unchanged. For development, run `cargo run -p dawsu-timing-app --bin dawsu-timing --locked`.
