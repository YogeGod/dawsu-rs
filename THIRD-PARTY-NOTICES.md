# Third-party notices

dawsu!'s source code is licensed under the GNU General Public License v3.0 or later (`GPL-3.0-or-later`; see [LICENSE](LICENSE)). Some of its code is ported from projects under the MIT Licence and keeps their notices (ADR 0027). When compiled with the default `bundle-osu-defaults` Cargo feature, it also bundles osu!'s default sounds under **CC BY-NC 4.0** (isolated in `assets/osu-defaults-cc-by-nc/`; see the last section). Building with `--no-default-features` excludes those CC BY-NC assets and uses lightweight synthesized fallbacks instead.

## osu!lazer (ppy/osu)

Ported at commit `131fe72a15581049401a588a13684938d4d0e0c7` (release 2026.1026.0). Short file names are in `crates/dawsu-hitsounding/src/lazer/`; files elsewhere are named by their full path:

- `control_points.rs`: osu.Game/Beatmaps/Formats/LegacyBeatmapDecoder.cs, osu.Game/Beatmaps/Legacy/LegacyControlPointInfo.cs, osu.Game/Beatmaps/ControlPoints/
- `samples.rs`: osu.Game/Rulesets/Objects/Legacy/ConvertHitObjectParser.cs, osu.Game/Audio/HitSampleInfo.cs, osu.Game/Skinning/LegacySkin.cs, osu.Game/Skinning/LegacyBeatmapSkin.cs
- `slider_path.rs`: osu.Game/Rulesets/Objects/Legacy/ConvertHitObjectParser.cs, osu.Game/Rulesets/Objects/SliderPath.cs
- `slider_events.rs`: osu.Game/Rulesets/Objects/SliderEventGenerator.cs
- `crates/dawsu-hitsounding/src/rules.rs` follows osu.Game.Rulesets.Osu/Objects/Slider.cs, osu.Game.Rulesets.Osu/Beatmaps/OsuBeatmapConverter.cs, osu.Game/Rulesets/Objects/Legacy/ConvertSlider.cs and osu.Game/Rulesets/Objects/Legacy/LegacyRulesetExtensions.cs
- `crates/dawsu-osu-format/src/number.rs` and `records.rs` follow osu.Game/Beatmaps/Formats/Parsing.cs and ConvertHitObjectParser.cs
- `crates/dawsu-editor/src/tempo.rs` (section lookup and snapping) follows osu.Game/Beatmaps/ControlPoints/ControlPointInfo.cs
- `apps/tauri/dist/app.js` (snap colours) follows osu.Game/Screens/Edit/BindableBeatDivisor.cs and osu.Game/Graphics/OsuColour.cs

```
Copyright (c) 2025 ppy Pty Ltd <contact@ppy.sh>.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE.
```

## osu!framework (ppy/osu-framework)

Ported at commit `06e28ecb30f9136304a4cd8889550884bf05a346` (release 2026.1019.0), into `crates/dawsu-hitsounding/src/lazer/path_approximator.rs`: osu.Framework/Utils/PathApproximator.cs, osu.Framework/Utils/CircularArcProperties.cs, osu.Framework/Utils/Precision.cs

```
Copyright (c) 2024 ppy Pty Ltd <contact@ppy.sh>.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE.
```

## Mapping Tools (OliBomby/Mapping_Tools)

`crates/dawsu-hitsounding/src/copy.rs` follows the behaviour and options of the Hitsound Copier in Mapping Tools (https://github.com/OliBomby/Mapping_Tools), by OliBomby and contributors, licensed under the MIT Licence. Its licence file holds no copyright line; the permission notice is the one above.

## Rust crates used by `dawsu-hitsounding`

Each is used under its MIT Licence (where a crate offers a choice, MIT is the one taken). The permission notice is the one above; the copyright lines are those of each crate's `LICENSE-MIT` file, and the crates whose file has none are listed by their authors.

- roxmltree 0.21.2 (reads Cubase `.drm` files, ADR 0046): Copyright (c) 2018 Yevhenii Reizner
- memchr 2.8.3 (used by roxmltree and serde_json): Copyright (c) 2015 Andrew Gallant
- serde 1.0.229, serde_core 1.0.229, serde_derive 1.0.229 and serde_json 1.0.154 (read and write `.dawsudrum` files, ADR 0047): Erick Tryzelaar and David Tolnay; no copyright line in the licence file
- itoa 1.0.19 and zmij 1.0.23 (used by serde_json): David Tolnay; no copyright line in the licence file
- At build time only (procedural macros, not shipped): proc-macro2, quote, syn and unicode-ident (MIT; unicode-ident's Unicode data is under the Unicode License v3)

## Rust crates used by `dawsu-osu-format`

Used to read and write `.osz` archives (ADR 0048). Each is used under its MIT Licence where it offers a choice; the permission notice is the one above, and the copyright lines are those of each crate's licence file.

- zip 9.6.0: Copyright (c) 2014 Mathijs van de Nes
- flate2 1.1.11: Copyright (c) 2014-2026 Alex Crichton
- crc32fast 1.5.5: Copyright (c) 2018 Sam Rijs, Alex Crichton and contributors
- cfg-if 1.0.5: Copyright (c) 2014 Alex Crichton
- hashbrown 0.17.1: Copyright (c) 2016 Amanieu d'Antras
- indexmap 2.14.2 and equivalent 1.0.3: the indexmap authors (licence files without a name)
- typed-path 0.13.0: Chip Senkbeil (no copyright line in the licence file)
- zeroize 1.9.1 and zeroize_derive 1.5.0: Copyright (c) 2018-2026 The RustCrypto Project Developers
- getrandom 0.4.3: Copyright (c) 2018-2026 The rust-random Project Developers
- windows-sys 0.61.2 and windows-link 0.2.1 (Windows only): Copyright (c) Microsoft Corporation
- constant_time_eq 0.6.1: used under MIT-0, which asks for no notice; listed for completeness
- zlib-rs 0.6.8: (C) 2024 Trifecta Tech Foundation, under the zlib licence, which asks only that its origin is not misrepresented and that its notice stays in its source

## Svelte (sveltejs/svelte)

The editor's Svelte parts in `apps/tauri/dist/ui/ui.js` include the Svelte 5.57.3 runtime, compiled in by Vite. It is used under the MIT Licence; the text below is Svelte's `LICENSE.md`. Vite and the Svelte compiler run only at build time and ship nothing.

```
Copyright (c) 2016-2025 [Svelte Contributors](https://github.com/sveltejs/svelte/graphs/contributors)

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

## Lucide (lucide-icons/lucide)

The transport icons in `apps/tauri/ui/src/icons/` (compiled into `apps/tauri/dist/ui/ui.js`) are Lucide icons, as the v3 design uses: skip-back, skip-forward, repeat-2, square, play, chevron-left, chevron-right, copy, check, locate-fixed, crosshair, undo-dot, folder and folder-open. The menus keep the matching icons in `apps/tauri/dist/studio-assets/icons/`, drawn as images, with the menu rows' own Lucide icons from the v3 design: align-horizontal-justify-center, align-horizontal-space-around, arrow-left-to-line, arrow-right-to-line, audio-waveform, bookmark-plus, chart-no-axes-column, chevrons-down-up, chevrons-up-down, clipboard, copy-plus, drum, ear, file-plus, keyboard, layers, layout-panel-left, list-collapse, list-filter, move-horizontal, music, package, package-open, plus, repeat, rotate-ccw, scissors, search, shield, square-dashed, square-dashed-mouse-pointer, tag, trash-2, volume-2, zoom-in and zoom-out. Lucide is used under the ISC Licence; the text below is Lucide's `LICENSE`.

```
ISC License

Copyright (c) for portions of Lucide are held by Cole Bemis 2013-2022 as part of Feather (MIT). All other copyright (c) for Lucide are held by Lucide Contributors 2022.

Permission to use, copy, modify, and/or distribute this software for any purpose with or without fee is hereby granted, provided that the above copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
```

## Downloaded only when the user asks for drum separation (not shipped)

dawsu! does not include these files. Playback › Separate drums (AI)… downloads them into dawsu!'s app data folder, and `crates/dawsu-application/src/stem_separation.rs` refuses any file whose SHA-256 differs from the pinned one.

- **ONNX Runtime 1.22.0** (Microsoft, MIT Licence), from the official `Microsoft.ML.OnnxRuntime` NuGet package.
- **HT-Demucs ONNX model** `htdemucs_fp16weights.onnx`, from the Hugging Face repository `StemSplitio/htdemucs-onnx` at revision `d54ed9eb60e258ea82131c6ee14578628816456a`. That repository is marked MIT. It converts Meta's Demucs (facebookresearch/demucs, MIT code), whose README says the licence of the trained weights is not clear.

## osu! default sounds (ppy/osu-resources, optional `bundle-osu-defaults` feature)

When compiled with the default `bundle-osu-defaults` Cargo feature, dawsu! bundles 21 of osu!'s default sounds, unchanged: hitnormal, hitwhistle, hitfinish, hitclap, sliderslide, slidertick and sliderwhistle for the normal, soft and drum sets. They are isolated in `assets/osu-defaults-cc-by-nc/`, copied from [`osu.Game.Resources/Skins/Legacy/`](https://github.com/ppy/osu-resources/tree/46d344264e5938e168cfbbd2c8fab5f572ebeda4/osu.Game.Resources/Skins/Legacy) at tag `2026.1021.0` (commit `46d344264e5938e168cfbbd2c8fab5f572ebeda4`).

Copyright (c) ppy Pty Ltd and osu-resources contributors. Licensed under the [Creative Commons Attribution-NonCommercial 4.0 International](https://creativecommons.org/licenses/by-nc/4.0/) licence; the full text is in `assets/osu-defaults-cc-by-nc/LICENSE.txt`. They are provided as-is, with no warranty. These audio assets are licensed separately from dawsu!'s `GPL-3.0-or-later` source code and may be shared for non-commercial purposes only, so any build compiled with `bundle-osu-defaults` must not be sold. Build with `--no-default-features` to omit them and use synthesized in-memory fallbacks. This is not an endorsement by ppy.
