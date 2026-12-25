# Sample browser: pop-out window, folder tree, pack filters (plan)

Date: 2026-12-12. Built: `apps/native/src/browser/` (`window.rs`, `tree_ui.rs`, `facets_ui.rs`, `wave_paint.rs`), `crates/dawsu-application/src/media_facets.rs` and `crates/dawsu-media-pool`. §3.10 overrides the sections before it.

![The recommended design: pop-out window (left), docked Media tab (right)](img/sample-browser-hero.png)

## 1. Goal and non-goals

**Goal.** Make the Media tab a sample browser that handles many hitsound packs well (owner request
2026-12-12, "mega cook on this"):

1. It opens as its own OS window (movable to a second screen) and keeps a compact docked mode in
   the side panel. One state, two views.
2. A place picker shows where browsing starts. A folder tree shows the folders; the list shows the
   picked folder's samples.
3. Filters as DAW browsers have them: pack, role, hitsound slot, user tags, favorites, text
   search; sort by name, pack, length and date. Filters in different groups combine.
4. Pack awareness: several packs side by side, with a credit line from the pack preset data.
5. See better: larger rows, a waveform thumbnail per row, duration, play on select, keyboard use.
6. No blocking: scans and thumbnails run on background workers, cached through `dawsu-media-pool`.

**Non-goals.**
- No automatic hit placement, no "apply pack to map" (osu! RC; the pack-preset session's open
  question 1 owns "Apply pack preset").
- No audio copied from packs, no download of packs.
- No new third-party dependency.
- No change to Mapset/Library/Custom location rules, drop rules or import rules.
- No redesign of colors or chrome: the redesign branch (`feat/app-redesign`) owns that.

## 3. Design

### 3.1 One state, two views

`Browser` stays the single state (place, folder, query, facets, selection, scroll). It gains
`window: BrowserWindow { open: bool }`. Two view functions draw it:

- `browser::show_docked(ui, app, scene, &mut Browser)` — today's Media tab, condensed: place combo
  + pop-out button, a folder button (opens the tree as a drop-down), search, one row of filter
  buttons (`Pack · n ▾`, `Role ▾`, `Slot ▾`, `★`, `More ▾` = the old Rate/Bits/Size/Date drawer),
  the list (34 px rows, small waveform, role badge), the preview card.
- `browser_window::show_wide(ui, app, scene, &mut Browser)` — the window body: places + folder tree
  + collections on the left; filter area, list (40 px rows: star, play, waveform, name + pack,
  role, slot, length, date) and a preview strip with the pack credit line.

`browser_window::show_viewport(ctx, ...)` hosts `show_wide` in `show_viewport_immediate`
(id `sample-browser`, 1180×760, same icon as the Map preview). The close button or **Dock** sets
`open = false`. `lib.rs` gets one call, no new field. Tests call `show_wide` directly in a harness,
so kittest needs no viewport support.

What the side panel shows while the window is open is **owner question 1** (picture below).

### 3.2 Facets: pack, role, slot

Computed in `dawsu-application` (new `media_facets.rs`), pure functions over index entries, no
disk reads:

- **Pack** = the top folder under the root (`top_folder`, exists). If a built-in pack preset
  matches that folder's file names (≥ 60 % of the preset's named files present, matched by name in
  any case and `.wav/.ogg/.mp3`, the same rule as `find_files`), the pack gets the preset's name,
  authors, source link, licence line and trust (`roles_from`, `slots_from`). Otherwise it is
  "<folder> (folder)" with no credits. Files at the root are pack "(root)".
- **Role** ∈ Kick, Snare, Hat, Clap, Cymbal, Tom, Other. From the preset's role when the file is
  in a matched pack, else from the existing filename classifier (`classify_sample_tag`). Preset
  roles are free text ("High Tom", "Snare 2 or Clap", "Hi-Hat (open)", "Crash (left)", "Ride",
  "Whistle"), so one tested normalizer maps them. Each row keeps its source: `preset`, `name`
  (filename guess) or `listen` (preset says "listen to check": `author_guide` or `dawsu`). The
  preview line says so in plain words.
- **Slot** = osu! sample identity from the file name (`read_sample_file_name`, exists), else the
  preset's slot (for `Kick.wav` and similar). Shown as `soft-hitclap`, `drum-hitnormal2`.
  The slot filter is a 3×4 grid (normal/soft/drum × hitnormal/whistle/finish/clap) plus a custom
  index choice (any / default / 2 / 3+). Slider sounds count as slot "slider".

Facets are computed once per index snapshot (cached with the same `Arc` pointer key the query
cache uses), and counts once per query
change.

### 3.3 Query and sort

- `dawsu-media-pool::query`: add `SortColumn::Date` (mtime) and a folder scope
  (`folder: Option<String>`, `subfolders: bool`; prefix match on `rel_path`, `/` separators).
- `dawsu-application`: new `BrowserQuery { media: MediaQuery, packs, roles, slots, tags,
  favorites_only }`. Rule: **AND across groups, OR inside a group** (the FL Studio manual and
  Bitwig docs show multi-select inside a filter; neither states the rule, so this is dawsu!'s
  choice and is written in the UI line "6 of 412 samples"). Sort adds `Pack` (pack name, then
  name). `query_media_pool` keeps its current signature for old callers.
- Counts per facet value use the other groups' filters (the usual "how many would I get" count).

### 3.4 Tags and favorites (saved user data)

New `dawsu-application::sample_tags`: `SampleTags { favorites, tags: name → color, files: key →
tag names }`, key = normalized root key + `/` + `rel_path`. Saved to
`%LOCALAPPDATA%\dawsu-rs\sample-tags.json` (`app.data_root()`) with `safe_write`, versioned
(`format: 1`). Loaded on a background thread on first use; saved after each change the same way
preferences are saved today. Never written beside pack or mapset files. A moved or renamed file
loses its tag (stated limit). **Owner question 3.**

Keys: `F` toggles favorite on the selected rows; the row's star does the same; right-click a row →
"Add tag ▸".

### 3.5 Waveforms (Cubase-style) and thumbnails

**Owner direction 2026-12-12:** today's 40-bar outline "does not tell you enough about the
transient" and makes the attack look late. Replace it, in the rows and in the preview strip, with a
Cubase-style waveform: true **min/max per pixel column** (asymmetric, not mirrored abs peaks), a
light peak outline, and a stronger **RMS core** inside it. No minimum bar height, no bar gaps, so
silence before the attack shows as a flat line and the attack sits where it really is.

![Waveforms: today's bars vs Cubase-style peak + RMS](img/sample-browser-waveforms.png)

Data:
- `WaveColumns { min: Vec<i8>, max: Vec<i8>, rms: Vec<u8> }` from decoded samples (all channels
  folded per frame), built by one pure function in `dawsu-media-pool::thumbs` (`wave_columns(samples,
  channels, n)`), tested on a synthetic click: the column of the click is the first non-zero one.
- **Row thumbnails:** 256 columns stored per file (768 bytes; 8,000 files about 6 MB of cache).
  Drawn by folding the 256 columns down to the row's pixel width (min of mins, max of maxes,
  RMS by root mean square), so a 120 px thumbnail is still exact per pixel.
- **Preview strip:** the preview decode (already a background worker,
  `media_preview.rs:353`) also returns 2,048 columns; the strip folds them to its pixel width
  every frame (2,048 values, cheap). The old 40-bar `SampleOutline.peaks` stays for its other
  callers.
- Painted as two `egui::Mesh` strips (peak band, RMS band) plus two outline polylines per
  waveform: about 1,000 vertices for a row, 4,000 for the strip; no textures. A paint test checks
  that 20 visible rows stay under 2 ms of build time in release.

Thumbnail worker — new `dawsu-media-pool::thumbs::ThumbCache`:
- `request(root, entry)` for visible rows only; one worker thread, a bounded queue (latest 256
  requests, newest first, older ones dropped), cancel flag per root.
- Decodes with `dawsu_audio::decode_prefix_with_cancel` (first 4 s at most; a longer file's
  thumbnail shows its first 4 s and says so in the tooltip).
- Cache file per root `thumbs-<hash>.bin` beside the index cache, versioned, key = `rel_path` +
  size + mtime; written with `safe_write` after a batch. The index cache format does not change.
- `get(root, rel_path) -> Option<Arc<WaveColumns>>` never blocks; rows draw a flat line until ready
  and call `request_repaint_after(150 ms)` while the queue is not empty.

### 3.6 Keyboard

Up/Down move (existing), Space play/stop (existing), Enter assign to the active lane (existing),
`F` favorite, `Ctrl+F` focus search, Left/Right in the tree fold/open a folder, Esc clears the
search. In the window, keys go to the window that has focus (egui gives each viewport its own
input).

### 3.7 Drag and drop

Drag a row onto a lane works in the docked view (unchanged). A drag that starts in the pop-out
window most likely cannot drop on the main window (winit captures the mouse on the window where
the press began). Task 1 checks this. If it fails, the window uses Enter, double-click, **Assign
to lane** and **Import**, and owner question 1 decides how the side panel helps with drag.

### 3.9 Start at the attack (owner direction 2026-12-12)

The owner: a hitsound must be "perfectly on beat"; milliseconds of silence before the hit make
it flam against the player's keys. Must be a setting, on by default, and optional (some effect
sounds want their lead-in).

- **See it.** The thumbnail worker measures each file's `lead_ms` (silence below -60 dBFS) and
  `impact_ms` (time to half the peak), the same rules as `sample_checks` (`MAX_IMPACT_DELAY_MS`
  = 5 ms) and the Sample Editor's leading-silence trim. A row whose impact is over 5 ms gets a
  yellow `+12 ms` badge (tooltip: "Starts 12 ms late: the hit sounds after the beat"). Sort and
  a "Starts late" filter chip use it. The preview strip shades the lead-in and draws a line at the
  attack.
- **Fix it on the way in.** New preference `media_trim_to_attack` (default **on**), toggled by a
  "Start at attack" switch in the preview strip and the docked card. When on, Assign, Import and
  drag-drop of a sample with more than 0.5 ms of lead silence go through
  `dawsu-application::sample_trim::stage_trimmed(path)`: decode, `render_sample` with only
  `remove_leading_silence` (keeps the existing 0.5 ms anti-click margin), write a WAV to
  `%LOCALAPPDATA%\dawsu-rs\trimmed\<hash>\<name>.wav` with `safe_write`, and hand that path to
  the unchanged import code. The source pack file is never changed. A sample with no lead
  silence goes in as it is (no format change). One Undo step, as today.
- **Off:** samples go in exactly as now.
- Not in this slice: trimming samples already in the map (the Sample Editor and the sample check's
  auto-fix already do that).

## 3.10 Changes from `/plan-review` (2026-12-12, verdict: changes requested; all accepted)

- **C1 pack credits.** File names alone cannot tell most presets apart (Metal and midorijeon share
  all 12 names; Serendipity has no file list). A folder gets a preset's credits only on a **unique
  best** match: share ≥ 60 % **and** distinctive evidence: non-osu! file names (Practice 1), or
  for an osu!-named preset, the folder's name equals the preset name without the author's name
  (`[BASIC] Anime`), or an author word in the path plus the best share. A tie gives no credit
  and a "may be: A, B" line. Matching runs per folder that holds audio, and on the place's root
  itself (its folder name), so "pick the pack folder as the place" keeps the credit.
- **C2 tags store.** States `Loading | Ready | Refused(reason)`. Stars and `F` are off until
  `Ready`. A refused (corrupt or newer-format) file is never overwritten. One background writer,
  latest snapshot wins, generation-guarded (M7). The store is a `Browser`-owned service in
  `dawsu-application::sample_tags` with a revision counter for the query cache key.
- **M2/M3 keys and focus.** Docked: `F`, Left/Right, Esc go to the browser only while a row or the
  tree has focus (added to the hold-back list in `input.rs`); `Ctrl+F` focuses search only in the
  pop-out (it stays "Filter lanes" in the main window). The pop-out has its own focus flag that
  never feeds the main window's key routing.
- **M4 repaint.** Repaint only while a thumbnail request is in flight; failed decodes are marked.
  The pop-out redraws the whole app (immediate viewport): Task 1 records frame time.
- **M5 query.** One pass: base match, then facet bits, then all counts. Cache key adds facet
  filters, folder, tags revision. Budget test at 8,000 entries.
- **M6 thumbs.** Done in `thumbs.rs`: failed marker, duplicate requests skipped, files opened
  through `resolve_media_path`, bounded parse; plus `retain_only` prunes thumbnails of files the
  index no longer has.
- **M8 role.** Role replaces `MediaQuery.tag` and `BROWSER_TAGS`; buckets add **Perc**; sources:
  preset, then fingerprint tag when scanned, then file name. User tags are `user_tags`.
- **M9 lib.rs.** `browser` becomes a folder module (`browser/mod.rs`), so `lib.rs` keeps one line.
- **Minor:** `truncated` flag on the scan snapshot (not "exactly 8,000"), notice says "add the pack
  folder as a Custom folder"; row height is a parameter; leaving the Media tab does not stop the
  pop-out's preview; pop-out actions follow the busy/modal checks; Task 1 checks ghost drops (else
  the wide view sets no drag payload); thumbnail peaks stay in `dawsu-media-pool` because they are
  cache data next to the index (deps: foundation + audio, allowed); the tree starts folded;
  final screenshots are real renders.

```mermaid
flowchart LR
  subgraph native[apps/native]
    D[show_docked] --> S[(Browser state)]
    W[show_wide in viewport] --> S
    S --> T[browser_table rows]
    S --> F[browser_facets]
    S --> TR[browser_tree]
  end
  subgraph appl[dawsu-application]
    Q[BrowserQuery + facets] --> PP[pack_presets via dawsu-sound-sets]
    TG[sample_tags store]
    PV[media preview]
  end
  subgraph pool[dawsu-media-pool]
    IX[MediaPoolCache index] --> TRE[folder tree from rel_paths]
    TH[ThumbCache worker]
    QY[query: folder scope, Date sort]
  end
  S -->|query| Q --> QY --> IX
  T -->|visible rows| TH
  T -->|select| PV
  F -->|favorite/tag| TG
```

## 4. Owner questions (pictures)

**Decided 2026-12-12 (owner, popup):** Q1 = A (picked card), Q2 = A (filter columns), Q3 = tags + favorites in `sample-tags.json`. Owner chose to chain review, build, gate, screenshots and test exe.

![Question 1: what the side panel does while the window is open](img/sample-browser-q1-popout.png)

![Question 2: filter layout in the window](img/sample-browser-q2-filters.png)

## 5. Manual check without a result

Task 1 was to drag a sample from the pop-out window onto the main window by hand, in the built app
on a copied map. No result is written down here, so whether it works is still open.

## 6. Risks and mitigations

- **Cross-window drag fails.** Expected; covered by Q1 and the Assign/Import buttons.
- **Thumbnail decode cost.** One worker, visible rows only, 2 s prefix, cache on disk. Large
  libraries fill slowly but the UI never waits.
- **Wrong role.** Many preset roles are "listen to check"; the UI says so and never hides a file
  because of a guessed role when the role filter is off.
- **Immediate viewport cost.** `show_wide` runs only while the window is open; the query cache is
  shared, so the second view costs paint only.
- **`lib.rs` ratchet.** One added line, inside the +25 margin; the host lives in `browser_window.rs`.

## 7. Open assumptions

- The facet match threshold (60 %) is a guess; tests pin it, the owner can change it.
- Folder tree shows only folders that hold audio (built from the index, no second scan).
- Bitwig/FL Studio behavior cited from their manuals (bitwig.com/userguide common_browser_elements,
  image-line.com browser.htm); Cubase MediaBay attribute columns are unconfirmed (third-party guide).
- Window size and position are not remembered between runs in this slice (add when asked).
