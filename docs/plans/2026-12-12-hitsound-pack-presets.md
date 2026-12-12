# Hitsound pack presets and drum maps (report)

Date: 2026-12-12. Branch `feat/hitsound-pack-presets` (worktree `E:\dev-caches\wt-hs-pack-presets`),
not merged, not pushed.

## TL;DR

- **Trust level:** for midorijeon's kits the slots are sure (his files carry osu! sample names), but
  the drum names (Kick, Snare, Tom) are read from his guide. Nobody has listened to any file. Treat
  every drum name as "listen to check". For Lasse's two presets the layout is his own (his guide)
  and the slot names come from his own ranked maps, where his kick and snare files were measured.
- 10 presets for 4 real, public hitsound packs (Lasse's samples, midorijeon's `[PRESETS]` kits,
  Drum-Hitnormal's "Practice 1" set, Serendipity's 2014 custom sampleset). Each maps every file of
  the pack to an osu! sample slot and comes with a drum map in dawsu!'s own `.dawsudrum` format.
- **Author presets first.** Where an author ships their own layout (Lasse's guide techniques,
  midorijeon's `[PRESETS]` folders, Net0's slot-named folders, Serendipity's readme), the preset
  follows it. dawsu! chose the slots only for Drum-Hitnormal's set, which is keysounds.
- **No audio is copied.** No pack states a licence, so a preset holds only the mapping, the
  credits and the download link. A test fails if any audio file lands in the preset folder.
- **Not yet in the app.** The data and its loader live in `dawsu-sound-sets` with tests. Showing
  them in Drum Map Setup is a separate step and needs your call (open question 1).

## Where it lives and in what format

```
crates/dawsu-sound-sets/
  hitsound-packs/
    CREDITS.md                         every pack: authors, source, licence
    <pack-id>.json                     one preset: credits + sample -> slot + drum role + MIDI note
    drum-maps/<map name>.dawsudrum     the pack's drum map, generated from its .json
  src/pack_presets.rs                  loader, checks, drum-map builder, folder matcher
  src/pack_presets/tests.rs            tests
```

Why here: a pack preset is sound-set domain data (which sample fills which slot), so it belongs in
`dawsu-sound-sets` (task rule, ADR 0024). The drum maps reuse the existing `.dawsudrum` format and
`write_dawsudrum`, so the app can open them with **View > Open drum map...** today.

Why JSON and not Rust: the presets are data. Each `.json` file is read with `serde`, unknown fields
are refused, and a `format: 1` field lets the format change later. The drum maps are generated
from the JSON (`cargo test -p dawsu-sound-sets -- --ignored write_pack_drum_maps`); a test checks
that each file is still exactly what dawsu! writes for its JSON.

One preset file (abridged):

```json
{
  "format": 1,
  "id": "midorijeon-n-hc-kicks-anime",
  "name": "midorijeon [N-HC KICKS] Anime",
  "authors": [{ "name": "midorijeon" }],
  "source": "https://drive.google.com/drive/folders/1kC2cUYk5rJp6wlIA2dOKyDGSNPX1VlaZ",
  "guide": "https://docs.google.com/document/d/1yr5w8D7jt7LwN8CfgDNfJicbONR3wS4nbgyiISy9NIE",
  "license": "None stated.",
  "redistribution": "not_stated",
  "layout": "Kick on normal-hitclap, snare on soft-hitclap; ...",
  "roles_from": "author_guide",
  "slots_from": "file_name",
  "drum_map": "midorijeon [N-HC KICKS] Anime.dawsudrum",
  "samples": [
    { "file": "normal-hitclap.ogg", "role": "Kick", "slot": "normal-hitclap", "midi_note": 36 }
  ]
}
```

`roles_from` and `slots_from` say how sure a mapping is: `file_name` (the pack's own names say it),
`author_readme`, `author_guide` (the guide names the slot's job; nobody listened to the file),
`author_maps` (the author's own ranked maps use the samples on these slots) or `dawsu` (dawsu!
chose it from common practice). A sample with no `file` means the file list was
not seen; dawsu! then looks for the slot's own name.

Code API (`dawsu_sound_sets::pack_presets`): `built_in_pack_presets()`, `read_pack_preset(text)`,
`PackPreset::drum_map()` / `drum_map_text()`, and `PackPreset::find_files(folder)`. `find_files`
looks in a folder the user downloaded (and one level of subfolders) for each sample by name in any
case, or as `.wav`/`.ogg`/`.mp3`. It has no caller yet; it is the piece an "Apply pack preset"
button needs (open question 1).

Slider sounds (`soft-sliderslide` and so on) are in the presets but get no drum-map row:
`.dawsudrum` refuses slider lanes.

Two rows can share a pad: "Kick" and "Kick (C2)" both play 36. That is safe: a drum render maps
each lane to its note (`render_notes` in `dawsu-hitsounding/src/drums.rs`), and no code maps a played
note back to one row.

## How the packs were found

- **Web** (full notes: `side-session-notes/.../hitsound-packs-web-research.md`): the osu! forum,
  the osu! wiki, HackMD, GitHub, and the libraries listed in chapter 5 of Leomine's "Hitsound
  Resource Guide" (it already lists "dawsu! by Yoge God (WIP)" under tools).
- **This PC**: a search of folder and file names (depth 4-5) on C:, D:, E: and F: found no
  downloaded hitsound pack (only dawsu!'s own drum corpus). A pack in a deeper or oddly named folder
  would be missed. The osu! `Songs` folder (read-only) has maps by Lasse, Net0, Leomine and Kibbleru;
  their sample file lists were read as evidence of real practice (below).

## Packs

| Pack | Author | Source | Licence | Files seen | Preset? |
| --- | --- | --- | --- | --- | --- |
| midorijeon `[PRESETS]` (12 kits) | midorijeon | [Drive](https://drive.google.com/drive/folders/1kC2cUYk5rJp6wlIA2dOKyDGSNPX1VlaZ) | none stated | yes, 7 of 12 kits | **6 presets** (`[MANIA] midorijeon` was seen but is a mania keysound kit with free file names; 5 kits not opened) |
| Practice 1 set | Drum-Hitnormal | [Drive](https://drive.google.com/open?id=1QrRoLkhigq2r3zdEA8dU7WU4iMdIsvli), [guide](https://osu.ppy.sh/community/forums/topics/573344) | none stated | yes, 15 files | **1 preset** |
| Custom sampleset (2014) | Serendipity | [puu.sh zip](http://puu.sh/ctGvM/c2469cf7c2.zip), [post](https://osu.ppy.sh/community/forums/topics/15407) | none stated | readme only | **1 preset** |
| Lasse's HS library | Lasse | [hitsounds.lasse.moe](http://hitsounds.lasse.moe) (MEGA), [guide](https://docs.google.com/document/d/1tS5udToW_SEiCKNFSg7DUuZmsdroUOO8cRYEcwZV9P8) | none stated | two archives only: `hitsounding_starter_pack.zip` (1.9 MB, 2020) and `hitsounds_lasse_jan2021.7z` (257 MB); his own maps' sample folders | **2 presets** (his guide's techniques 1 and 2); exact pack file names: open question 3 |
| Net0's HS library | Net0 | [Drive](https://drive.google.com/drive/folders/1xpfSzxPxBH932BKHr5rk6lk6lGd1DbIq) | none stated | folders only (hundreds of files, many from commercial kits) | no: the built-in "Net0 hitsound kit" drum map covers its layout |
| Leomine's HS library | Leomine | [Drive](https://drive.google.com/drive/folders/1AZPvyRn2S1m75B3Zu9Hna-zrwhmzFHKe) | none stated | `Drummers/Clear` only: a pick-list of variants | no: not one kit |
| Mentai's samples | Mentai | s-ul.eu links in [his guide](https://osu.ppy.sh/community/forums/topics/722435) | none stated | no | no: single files; the built-in "Kick on normal-hitnormal" covers his layout |
| Foxy Grandpa's HS library | Foxy Grandpa | [Drive](https://drive.google.com/drive/folders/1p5iYlz2RwXVbEFs-BzreOMBm2A0x9Mw-) | none stated; holds FL Studio, MusicRadar and game samples | yes (unsorted) | no: open question 4 (its "gOwO" kit) |
| FAMoss basic pack, XiaoLinz 2019 pack, LordRaika, Natteke | various | see research notes | none stated | no | no |

Kibbleru wrote a guide but shares no pack. No osu! hitsound pack exists on GitHub.

### Which authors ship their own presets or mapping sheets

| Author | Own layout? | Used how |
| --- | --- | --- |
| Lasse | yes: his guide's 3 techniques name the slots; his ranked maps show them in use | 2 presets (technique 3 is osu!'s default sounds only, so no pack; the built-in "Kick and snare on hitnormals" covers it) |
| midorijeon | yes: 12 `[PRESETS]` folders, files already named for their slot | 6 presets, slots from his file names |
| Net0 | yes: the library's folder names say the slot ("3 - Kick" for `drum-hitnormal`...) | the built-in "Net0 hitsound kit" drum map already uses it; his folders hold hundreds of files per slot, so there is no one-file-per-slot pack to map |
| Serendipity | yes: the pack's readme lists every slot | 1 preset |
| Leomine, Mentai, Foxy Grandpa | no: sample lists or single files only | no preset |
| Drum-Hitnormal | no: keysounds with drum names | 1 preset, slots chosen by dawsu! |

No author ships a machine-readable preset file (for example a Mapping Tools or dawsu! file). The
"presets" are folders of slot-named files (midorijeon), folder names (Net0) or guide text (Lasse,
Serendipity).

### Lasse: how his layout was checked

His guide (Google Doc above) gives three techniques:

1. Kick on `normal-hitclap`, snare on `soft-hitclap`, the same cymbal and whistle on both sets. The
   normal/soft addition toggle (Ctrl+W / Ctrl+E) then switches between kick and snare. His main
   technique.
2. One snare on both claps, kick on `normal-hitnormal` ("drum-hitnormal is fine too").
3. osu!'s default sounds only: kick on `drum-hitnormal`, clap on `normal-hitnormal`.

Toms go "on drum-additions". The guide's setup picture is an image and was not read, so the exact
slot names of technique 1 were checked in his own ranked maps in `F:\osu!\Songs` (read-only). A
script measured each sample's brightness and low-end share (no file was copied):

| Map (beatmapset) | `normal-hitclap` | `soft-hitclap` | Other |
| --- | --- | --- | --- |
| BAND-MAID - I can't live without you (1093430) | kick: 69% of energy below 150 Hz | snare: 4.5 kHz, 2% low | the same whistle file on all three sets; the same cymbal on `soft-hitfinish` and `normal-hitfinish2`; toms on `drum-hitclap`/`drum-hitfinish` |
| Primary - Inai Sekai (560389) | snare | snare | kick on `normal-hitclap3`, `soft-hitclap3` and `drum-hitwhistle` (index 3) |
| Mitsuki Nakae - Ouka Enbu (688552) | (index 4 only) | snare | same tom files as BAND-MAID |

BAND-MAID uses technique 1 exactly: its objects are mostly soft hitnormals with normal-clap
additions (kick) and soft-clap additions (snare). The same tom and whistle files appear in all three
maps, so they are his kit. Which of `drum-hitclap` and `drum-hitfinish` is the higher tom differs
between maps, so the rows are "Tom 1" and "Tom 2".

## Slot conventions (drum role -> slot)

Sources: Lasse, Mentai, Kibbleru, Net0, Leomine, midorijeon, FAMoss and Serendipity guides (links in
`CREDITS.md` and the research notes), plus the 931-map survey in
`crates/dawsu-hitsounding/drum-map-presets/README.md`.

| Role | Usual slot | Agreement |
| --- | --- | --- |
| Crash | `soft-hitfinish`; second crash `normal-hitfinish` | strong |
| Snare / clap | `soft-hitclap`; heavy snare `normal-hitclap` | strong |
| Toms | high `drum-hitclap`, low `drum-hitfinish` | strong |
| Hi-hat / ride | `drum-hitwhistle` (Net0: closed hat on `soft-hitnormal`) | medium |
| Melody / whistle | `soft-hitwhistle`, then `normal-hitwhistle` | strong; "never a kick on whistle" (Lasse, Leomine) |
| **Kick** | `normal-hitnormal` (Mentai, midorijeon), `drum-hitnormal` (Net0, Leomine), `normal-hitclap` (Lasse's main technique) | **none**: three schools |
| Slider slide | custom `soft-sliderslide`, a quiet loop | common |
| Slider tick | left default or silenced (44-byte `blank.wav`) | common |

Local evidence from `F:\osu!\Songs` (read-only): Lasse's maps ship `normal-hitclap` plus
`soft-hitclap` and `drum-hitclap`/`drum-hitfinish` toms (kick-on-clap), and custom
`soft-sliderslide`; Leomine's "Your Idol" ships `drum-hitnormal`, `normal-hitnormal`,
`soft-hitclap`, `soft-hitfinish`, `drum-hitclap`; Net0's "Gurenge" uses only numbered files
(`drum-hitnormal2.ogg`...). Current Ranking Criteria: hitsound files are `.wav` or `.ogg`, at least
25 ms long, peak within 5 ms; silence uses the official 44-byte `blank.wav`.

## Mapping tables and drum maps

Each row is one sample: the pack file, the slot it goes on, the drum map's row name and the pad
(General MIDI drum note) a drum render plays. "-" is no note (whistles: a drum render leaves them
alone, as the built-in maps do). "C2" is custom index 2, the file with `2` in its name.

### Lasse technique 1 (kick and snare on claps) (roles from his guide; slots from his maps)

File names not seen: dawsu! looks for each slot's own name, which is how his maps name the files.

| Slot | Row | Pad |
| --- | --- | --- |
| normal-hitclap | Kick | 36 |
| soft-hitclap | Snare | 38 |
| soft-hitfinish | Cymbal | 49 |
| normal-hitfinish | Cymbal (normal) | 49 |
| drum-hitclap | Tom 1 | 48 |
| drum-hitfinish | Tom 2 | 45 |
| soft-hitwhistle | Whistle | - |
| normal-hitwhistle | Whistle (normal) | - |
| drum-hitwhistle | Whistle (drum) | - |

### Lasse technique 2 (kick on normal-hitnormal) (roles and slots from his guide)

| Slot | Row | Pad |
| --- | --- | --- |
| normal-hitnormal | Kick | 36 |
| soft-hitclap | Snare | 38 |
| normal-hitclap | Snare (normal) | 38 |
| soft-hitfinish | Cymbal | 49 |
| normal-hitfinish | Cymbal (normal) | 49 |
| drum-hitclap | Tom 1 | 48 |
| drum-hitfinish | Tom 2 | 45 |
| soft-hitwhistle | Whistle | - |
| normal-hitwhistle | Whistle (normal) | - |

### midorijeon [BASIC] Anime (roles from his guide's "Generic" method; files are slot-named)

| File | Slot | Row | Pad |
| --- | --- | --- | --- |
| `drum-hitnormal.ogg` | drum-hitnormal | Kick | 36 Bass Drum 1 |
| `soft-hitclap.ogg` | soft-hitclap | Snare | 38 Acoustic Snare |
| `drum-hitclap.ogg` | drum-hitclap | High Tom | 48 Hi-Mid Tom |
| `drum-hitfinish.ogg` | drum-hitfinish | Low Tom | 41 Low Floor Tom |
| `drum-hitwhistle.ogg` | drum-hitwhistle | Hi-Hat | 42 Closed Hi-Hat |
| `soft-hitfinish.ogg` | soft-hitfinish | Crash | 49 Crash 1 |
| `soft-hitwhistle.ogg` | soft-hitwhistle | Whistle | - |
| `soft-sliderslide.wav` | soft-sliderslide | (no row) | - |

### midorijeon [BASIC] Electronic

The Anime table, plus each file again with `2` in its name on C2 (`drum-hitnormal2.ogg` ->
drum-hitnormal2, row "Kick (C2)", pad 36; and so on for all eight, `soft-sliderslide2.wav`
included).

### midorijeon [BASIC] Metal and [BASIC] midorijeon (same 12 file names)

Roles here are dawsu!'s reading (`roles_from: "dawsu"`). The guide's slot names call
`normal-hitclap` a heavy snare and `drum-hitclap` a high tom, but its metal note puts the snare on
`drum-hitclap`. Listen to these two kits before trusting the drum names.

| File | Slot | Row | Pad |
| --- | --- | --- | --- |
| `normal-hitnormal.ogg` | normal-hitnormal | Kick | 36 |
| `drum-hitnormal.ogg` | drum-hitnormal | Kick 2 | 35 Bass Drum 2 |
| `normal-hitclap.ogg` | normal-hitclap | Snare | 38 |
| `soft-hitclap.ogg` | soft-hitclap | Snare 2 or Clap | 40 Electric Snare |
| `drum-hitclap.ogg` | drum-hitclap | High Tom | 48 |
| `drum-hitfinish.ogg` | drum-hitfinish | Low Tom | 41 |
| `drum-hitwhistle.ogg` | drum-hitwhistle | Hi-Hat | 42 |
| `soft-hitfinish.ogg` | soft-hitfinish | Crash | 49 |
| `normal-hitfinish.ogg` | normal-hitfinish | Crash 2 | 57 Crash 2 |
| `soft-hitwhistle.ogg` | soft-hitwhistle | Whistle | - |
| `normal-hitwhistle.ogg` | normal-hitwhistle | Whistle (normal) | - |
| `soft-sliderslide.wav` | soft-sliderslide | (no row) | - |

### midorijeon [N-HC KICKS] Anime (kick on normal-hitclap: his "Clap Alternation")

| File | Slot | Row | Pad |
| --- | --- | --- | --- |
| `normal-hitclap.ogg` | normal-hitclap | Kick | 36 |
| `soft-hitclap.ogg` | soft-hitclap | Snare | 38 |
| `drum-hitclap.ogg` | drum-hitclap | High Tom | 48 |
| `drum-hitfinish.ogg` | drum-hitfinish | Low Tom | 41 |
| `drum-hitwhistle.ogg` | drum-hitwhistle | Hi-Hat | 42 |
| `soft-hitfinish.ogg` | soft-hitfinish | Crash | 49 |
| `normal-hitfinish.ogg` | normal-hitfinish | Crash (normal) | 57 |
| `soft-hitwhistle.ogg` | soft-hitwhistle | Whistle | - |
| `normal-hitwhistle.ogg` | normal-hitwhistle | Whistle (normal) | - |
| `soft-sliderslide.wav` | soft-sliderslide | (no row) | - |

Plus every file again with `2` on C2 ("Kick (C2)" and so on), as the folder ships them.

### midorijeon [N-HN SNARES] Anime (snare on normal-hitnormal)

| File | Slot | Row | Pad |
| --- | --- | --- | --- |
| `drum-hitnormal.ogg` | drum-hitnormal | Kick | 36 |
| `normal-hitnormal.ogg` | normal-hitnormal | Snare | 38 |
| `soft-hitclap.ogg` | soft-hitclap | Clap | 39 Hand Clap |
| `drum-hitclap.ogg` | drum-hitclap | High Tom | 48 |
| `drum-hitfinish.ogg` | drum-hitfinish | Low Tom | 41 |
| `drum-hitwhistle.ogg` | drum-hitwhistle | Hi-Hat | 42 |
| `soft-hitfinish.ogg` | soft-hitfinish | Crash | 49 |
| `normal-hitfinish.ogg` | normal-hitfinish | Crash 2 | 57 |
| `soft-hitwhistle.ogg` | soft-hitwhistle | Whistle | - |
| `normal-hitwhistle.ogg` | normal-hitwhistle | Whistle (normal) | - |
| `soft-sliderslide.wav` | soft-sliderslide | (no row) | - |

### Drum-Hitnormal Practice 1 (roles from file names; slots chosen by dawsu!)

The guide uses these as keysounds. dawsu! puts drums on the normal set (as the guide's practice map
does), toms on the drum set, hats and cymbals on soft and drum, extras on C2/C3.

| File | Slot | Row | Pad |
| --- | --- | --- | --- |
| `Kick.wav` | normal-hitnormal | Kick | 36 |
| `Snare.wav` | normal-hitclap | Snare | 38 |
| `SnareOpenRimShot.wav` | normal-hitclap2 | Snare (open rimshot) | 40 |
| `RimShot.wav` | soft-hitclap | Rimshot | 37 Side Stick |
| `Tom1.wav` | drum-hitclap | Tom 1 | 48 |
| `Tom2.wav` | drum-hitclap2 | Tom 2 | 45 Low Tom |
| `Tom3.wav` | drum-hitfinish | Tom 3 | 41 |
| `HHClose.wav` | soft-hitnormal | Hi-Hat (closed) | 42 |
| `HHOpen.wav` | drum-hitwhistle | Hi-Hat (open) | 46 Open Hi-Hat |
| `Ride.wav` | drum-hitwhistle2 | Ride | 51 Ride 1 |
| `RideCup.wav` | drum-hitwhistle3 | Ride (cup) | 53 Ride Bell |
| `CrashLeft.wav` | soft-hitfinish | Crash (left) | 49 |
| `CrashRight.wav` | normal-hitfinish | Crash (right) | 57 |
| `China.wav` | soft-hitfinish2 | China | 52 Chinese Cymbal |
| `Splash.wav` | normal-hitfinish2 | Splash | 55 Splash |

### Serendipity custom sampleset (2014) (roles and slots from the pack's readme)

File names not seen: dawsu! looks for each slot's own name.

| Slot | Row | Pad |
| --- | --- | --- |
| normal-hitclap | Bass Drum | 36 |
| normal-hitnormal | Snare | 38 |
| normal-hitwhistle | Closed Hi-Hat | 42 |
| normal-hitfinish | Crash | 49 |
| soft-hitclap | High Floor Tom | 43 |
| soft-hitwhistle | High-Mid Tom | 48 |
| soft-hitfinish | Low Floor Tom | 41 |
| drum-hitnormal | Low-Mid Tom | 47 |
| drum-hitclap | Bass Drum (drum set) | 35 |
| drum-hitwhistle | Open Hi-Hat | 46 |
| drum-hitfinish | Ride | 51 |

(`soft-hitnormal` is silent in this pack, so it has no row.)

## Licensing

- No pack found states a licence or terms. dawsu! treats them as "may not be shared":
  `redistribution: "not_stated"` in every preset, no audio in the repository, a link to the
  author's own page.
- Net0's, Leomine's, Foxy Grandpa's and midorijeon's libraries hold third-party commercial samples
  (Cymatics, Bluezone, CYCdh, FL Studio, MusicRadar, game rips). This is another reason to link,
  never copy.
- A bundled starter kit would need a source with an explicit licence (for example a CC0 drum kit).
  None of the osu! community packs qualifies.

## Checks

`cargo test -p dawsu-sound-sets` (19 passed, 1 ignored: the drum-map writer),
`cargo test -p dawsu-application --test architecture` (11 passed) and
`cargo clippy -p dawsu-sound-sets --all-targets -- -D warnings`. Tests cover: every built-in preset
reads; ids and file names are unique; each drum map is exactly what dawsu! writes for its JSON;
`CREDITS.md` names every pack, author, source and licence; the folder holds no audio; bad slots,
duplicate slots, escaping paths and unknown fields are refused; slider sounds get no drum-map row;
`find_files` matches any case, other extensions, a subfolder and the slot name.

## Open questions for the owner

1. **Show them in the app?** Recommend: yes, as a "Pack presets" list in Drum Map Setup. Pick a
   preset, pick the downloaded pack folder, dawsu! copies the found files into the map under their
   slot names (one Undo step) and opens the pack's drum map. If yes: a new task in
   `dawsu-application` + `apps/native`. If no: the files stay usable by hand with
   **View > Open drum map...**.
2. **Show the 10 drum maps in the built-in drum map list now?** Recommend: not yet, because the list
   is the 11 layout presets and its count is tested; these belong to the pack list of question 1.
3. **Lasse's pack file names.** His two presets now exist (his guide's layout, checked in his own
   maps). They look for each sample under its osu! name. His MEGA folder
   (<https://mega.nz/folder/949EkByL#Sp4yr1pwpFMVY600J2fqVw>) holds only two archives, so the
   pack's own file names need a download. Recommend: you download `hitsounding_starter_pack.zip`
   (1.9 MB) and paste its file list; then the presets get a `file` per sample (about 15 minutes).
   If the starter pack holds a ready preset or template map, it replaces these. dawsu! still copies
   no audio.
4. **Foxy Grandpa's "gOwO" kit** (15 role-named files: Kick, Snare, HiHat, Crash 1-4, Toms). A
   good preset, but who made "gOwO" is unknown. Recommend: skip until the maker is known.
5. **Ask the authors?** midorijeon's guide invites contact on Discord. Recommend: ask midorijeon
   and Drum-Hitnormal if dawsu! may link their packs by name and, later, ship them. Yes/no changes
   only the `redistribution` field.
6. **Kick school by default.** There are three kick schools. Recommend: no default; the preset list
   shows each pack's own layout line.

## Plan register

Registered as `PL-HS-PACK-PRESETS` with no source, because the register only accepts a path that
exists on `main`. After the branch merges, run:

```
ravenseat plan edit PL-HS-PACK-PRESETS --set '{"sources":[{"path":"docs/plans/2026-12-12-hitsound-pack-presets.md"}]}'
```

## Next steps

```mermaid
flowchart TD
  A[Owner reads this report] --> B{Q1: pack presets in the app?}
  B -- yes --> C[Queue a task: Apply pack preset in Drum Map Setup]
  B -- no --> D[Keep data only; open drum maps by hand]
  A --> E{Q3: Lasse file list?}
  E -- pasted --> F[Add file names to the 2 Lasse presets]
  A --> G{Q5: ask authors?}
  G -- yes --> H[Owner contacts midorijeon and Drum-Hitnormal]
  C --> I[Review and merge feat/hitsound-pack-presets first]
```
