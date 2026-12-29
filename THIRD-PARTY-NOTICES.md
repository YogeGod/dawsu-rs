# Third-party notices

[← README](README.md) &nbsp;|&nbsp; [LICENSE](LICENSE) · [PRIVACY.md](PRIVACY.md)

dawsu!'s source code is licensed under the GNU General Public License v3.0 or later (`GPL-3.0-or-later`; see [LICENSE](LICENSE)). Some of its code is ported from projects under the MIT Licence and keeps their notices (ADR 0027). When compiled with the default `bundle-osu-defaults` Cargo feature, it also bundles osu!'s default sounds under **CC BY-NC 4.0** (isolated in [assets/osu-defaults-cc-by-nc/](assets/osu-defaults-cc-by-nc/); see the last section). Building with `--no-default-features` excludes those CC BY-NC assets and uses lightweight synthesized fallbacks instead.

## Mapset Verifier

The live hitsound checks and optional local verification protocol follow the behavior of [Mapset Verifier at 7a4c18d](https://github.com/Naxesss/MapsetVerifier/tree/7a4c18d), by Naxesss and Mapset Verifier contributors (GPL-3.0). dawsu! implements its own checks and descriptions. Mapset Verifier runs separately and is not distributed with dawsu!.

## osu!lazer (ppy/osu)

Ported at commit `131fe72a15581049401a588a13684938d4d0e0c7` (release 2026.1026.0). Short file names are in `crates/dawsu-hitsounding/src/lazer/`; files elsewhere are named by their full path:

- `control_points.rs`: osu.Game/Beatmaps/Formats/LegacyBeatmapDecoder.cs, osu.Game/Beatmaps/Legacy/LegacyControlPointInfo.cs, osu.Game/Beatmaps/ControlPoints/
- `samples.rs`: osu.Game/Rulesets/Objects/Legacy/ConvertHitObjectParser.cs, osu.Game/Audio/HitSampleInfo.cs, osu.Game/Skinning/LegacySkin.cs, osu.Game/Skinning/LegacyBeatmapSkin.cs
- `slider_path.rs`: osu.Game/Rulesets/Objects/Legacy/ConvertHitObjectParser.cs, osu.Game/Rulesets/Objects/SliderPath.cs
- `slider_events.rs`: osu.Game/Rulesets/Objects/SliderEventGenerator.cs
- `legacy_random.rs`: osu.Game/Utils/LegacyRandom.cs
- `crates/dawsu-hitsounding/src/rules.rs` follows osu.Game.Rulesets.Osu/Objects/Slider.cs, osu.Game.Rulesets.Osu/Beatmaps/OsuBeatmapConverter.cs, osu.Game/Rulesets/Objects/Legacy/ConvertSlider.cs and osu.Game/Rulesets/Objects/Legacy/LegacyRulesetExtensions.cs
- `crates/dawsu-hitsounding/src/playfield/catch.rs` follows osu.Game.Rulesets.Catch/Objects/JuiceStream.cs, osu.Game.Rulesets.Catch/Objects/BananaShower.cs and osu.Game.Rulesets.Catch/Beatmaps/CatchBeatmapProcessor.cs
- `crates/dawsu-osu-format/src/number.rs` and `records.rs` follow osu.Game/Beatmaps/Formats/Parsing.cs and ConvertHitObjectParser.cs
- `crates/dawsu-editor/src/tempo.rs` (section lookup and snapping) follows osu.Game/Beatmaps/ControlPoints/ControlPointInfo.cs
- `apps/native/src/theme.rs` (snap colours) follows osu.Game/Screens/Edit/BindableBeatDivisor.cs and osu.Game/Graphics/OsuColour.cs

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

`crates/dawsu-hitsounding/src/copy.rs` follows the behaviour and options of the Hitsound Copier in Mapping Tools (https://github.com/OliBomby/Mapping_Tools), by OliBomby and contributors, licensed under the MIT Licence. The sharing of sample numbers in `crates/dawsu-hitsounding/src/index_packing.rs` goes back to its Hitsound Studio, by way of hitsounds-rs (below). Mapping Tools' licence file holds no copyright line; the permission notice is the one above.

## hitsounds-rs (SEApodEErman/hitsounds-rs)

These parts are adapted from [hitsounds-rs](https://github.com/SEApodEErman/hitsounds-rs), by SEApodEErman and contributors, at commit 5dc0850d3480b1e04f636806f78c5d7b850aee2b, licensed under the MIT Licence:

- `crates/dawsu-hitsounding/src/volume_envelope.rs`: the points of a volume curve, how it is read and how it scales a volume (`crates/hs-core/src/volume.rs`)
- `crates/dawsu-hitsounding/src/index_packing.rs`: the choices for the hitnormal under a lone whistle, finish or clap (`crates/hs-core/src/project.rs`), and how sounds share sample numbers (`crates/hs-core/src/packing.rs`, itself modelled on Mapping Tools)
- `crates/dawsu-hitsounding/src/tick_render.rs`: the choice for hits on slider ticks (`crates/hs-core/src/diff.rs`), and the record of written ticks (`crates/hs-export/src/slider.rs`)
- `crates/dawsu-application/src/base_layer/mod.rs` and `rules.rs`: the Shared Base lane rules and how they are applied (`crates/hs-core/src/diff.rs`)
- `crates/dawsu-export/src/options.rs`: the choice where Export writes (`crates/hs-core/src/project.rs`)

Copyright (c) 2026 hitsounds-rs contributors. The permission notice is the one above.

## Rust crates used by `dawsu-hitsounding`

Each is used under its MIT Licence (where a crate offers a choice, MIT is the one taken). The permission notice is the one above; the copyright lines are those of each crate's `LICENSE-MIT` file, and the crates whose file has none are listed by their authors.

- roxmltree 0.21.2 (reads Cubase `.drm` files, ADR 0046): Copyright (c) 2018 Yevhenii Reizner
- memchr 2.8.3 (used by roxmltree and serde_json): Copyright (c) 2015 Andrew Gallant
- serde 1.0.229, serde_core 1.0.229, serde_derive 1.0.229 and serde_json 1.0.157 (read and write `.dawsudrum` files, ADR 0047): Erick Tryzelaar and David Tolnay; no copyright line in the licence file
- itoa 1.0.19 and zmij 1.0.23 (used by serde_json): David Tolnay; no copyright line in the licence file
- At build time only (procedural macros, not shipped): proc-macro2, quote, syn and unicode-ident (MIT; unicode-ident's Unicode data is under the Unicode License v3)

## pamuso (nisico3/pamuso)

`crates/dawsu-pamuso/pamuso/` is an unchanged copy of [pamuso](https://github.com/nisico3/pamuso) 1.0.1, Nisico's C library for `.osu` files, at commit `a1d80dc4a5e1b7393b1a7afab93df65d2b6efa09b4ed75fd093013d38062e68c`, licensed under the MIT Licence:

```
Copyright (c) 2026 Nicolo' Sireti

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

## Rust crates used by `dawsu-osu-format`

Used to read and write `.osz` archives (ADR 0048). Each is used under its MIT Licence where it offers a choice; the permission notice is the one above, and the copyright lines are those of each crate's licence file.

- zip 9.6.0: Copyright (c) 2014 Mathijs van de Nes
- flate2 1.1.11: Copyright (c) 2014-2026 Alex Crichton
- crc32fast 1.5.5: Copyright (c) 2018 Sam Rijs, Alex Crichton and contributors
- cfg-if 1.0.5: Copyright (c) 2014 Alex Crichton
- hashbrown 0.17.1: Copyright (c) 2016 Amanieu d'Antras
- indexmap 2.14.2 and equivalent 1.0.3: the indexmap authors (licence files without a name)
- typed-path 0.13.0: Chip Senkbeil (no copyright line in the licence file)
- zeroize 1.9.2 and zeroize_derive 1.5.0: Copyright (c) 2018-2026 The RustCrypto Project Developers
- getrandom 0.4.3: Copyright (c) 2018-2026 The rust-random Project Developers
- windows-sys 0.61.2 and windows-link 0.2.1 (Windows only): Copyright (c) Microsoft Corporation
- constant_time_eq 0.6.1: used under MIT-0, which asks for no notice; listed for completeness
- zlib-rs 0.6.8: (C) 2024 Trifecta Tech Foundation, under the zlib licence, which asks only that its origin is not misrepresented and that its notice stays in its source

## Native UI, audio, and workspace Rust crates

`dawsu-native` (`apps/native`) and the workspace crates under `crates/` use the following direct third-party crates under their permissive licences (MIT, Apache-2.0, Zlib, ISC, BSD, or MPL-2.0, all compatible with `GPL-3.0-or-later`; full transitive licence metadata is recorded in `Cargo.lock`):

- `eframe` / `egui` 0.37 (Emil Ernerfeldt and egui contributors, MIT OR Apache-2.0) — native UI and `wgpu` rendering
- `rfd` 0.17.2 (PolyMeilex, MIT) — native OS file dialogs
- `image` 0.25.10 (image-rs contributors, MIT OR Apache-2.0) — PNG/JPEG decoding
- `cpal` 0.18.2 (RustAudio contributors, Apache-2.0) — cross-platform audio output
- `midir` 0.11 (Boddlnagg, MIT) — MIDI device I/O
- `symphonia` 0.6.0 (Project Symphonia contributors, MPL-2.0) — MP3/OGG/WAV/FLAC audio decoding
- `signalsmith-stretch` 0.1.3 (Geraint Luff / Signalsmith Audio, MIT) — time-stretching DSP
- `vorbis_rs` 0.5.6 (aoTuV / libvorbis bindings, BSD-3-Clause) — Ogg Vorbis encoding
- `reqwest` 0.13 (Sean McArthur, MIT OR Apache-2.0) — HTTPS client for optional stem model downloads (`dawsu-stems`); update checks call the system `curl`
- `sha2` 0.10 (RustCrypto Developers, MIT OR Apache-2.0) — SHA-256 verification
- `ort` 2.0.0-rc (pyke.io, MIT OR Apache-2.0) — dynamic ONNX Runtime bindings for optional stem separation
- `windows` 0.62.2 (Microsoft, MIT OR Apache-2.0) — Win32 API bindings for the audio backends in `dawsu-audio`

## Steinberg VST 3 SDK (`native/vst3-host/`)

The isolated VST3 host executable (`dawsu_vst3_host.exe`, built from `native/vst3-host/CMakeLists.txt` and `native/vst3-host/host.cpp`) links against the Steinberg VST 3 SDK (3.8+), which is licensed under the MIT License (Copyright (c) Steinberg Media Technologies GmbH). VST is a trademark of Steinberg Media Technologies GmbH, registered in Europe and other countries.

## Bundled fonts (`apps/native/assets/fonts/`)

- **Inter** (`Inter-Variable.ttf`, Copyright 2020 The Inter Project Authors) — SIL Open Font License 1.1; full licence text in `apps/native/assets/fonts/OFL-Inter.txt`.
- **Roboto Mono** (`RobotoMono-Regular.ttf`, Copyright 2015 The Roboto Mono Project Authors) — SIL Open Font License 1.1; full licence text in `apps/native/assets/fonts/OFL-RobotoMono.txt`.
- **Lato** (`Lato-Regular.ttf`, `Lato-Semibold.ttf`) — unmodified faces from the Design C reference.

The three font families share the following license.

```text
Copyright (c) 2011-2015 by tyPoland Lukasz Dziedzic (http://www.typoland.com/) with Reserved Font Name "Lato". Licensed under the SIL Open Font License, Version 1.1 (http://scripts.sil.org/OFL).
This Font Software is licensed under the SIL Open Font License, Version 1.1.
This license is copied below, and is also available with a FAQ at:
https://scripts.sil.org/OFL


-----------------------------------------------------------
SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007
-----------------------------------------------------------

PREAMBLE
The goals of the Open Font License (OFL) are to stimulate worldwide
development of collaborative font projects, to support the font creation
efforts of academic and linguistic communities, and to provide a free and
open framework in which fonts may be shared and improved in partnership
with others.

The OFL allows the licensed fonts to be used, studied, modified and
redistributed freely as long as they are not sold by themselves. The
fonts, including any derivative works, can be bundled, embedded,
redistributed and/or sold with any software provided that any reserved
names are not used by derivative works. The fonts and derivatives,
however, cannot be released under any other type of license. The
requirement for fonts to remain under this license does not apply
to any document created using the fonts or their derivatives.

DEFINITIONS
"Font Software" refers to the set of files released by the Copyright
Holder(s) under this license and clearly marked as such. This may
include source files, build scripts and documentation.

"Reserved Font Name" refers to any names specified as such after the
copyright statement(s).

"Original Version" refers to the collection of Font Software components as
distributed by the Copyright Holder(s).

"Modified Version" refers to any derivative made by adding to, deleting,
or substituting -- in part or in whole -- any of the components of the
Original Version, by changing formats or by porting the Font Software to a
new environment.

"Author" refers to any designer, engineer, programmer, technical
writer or other person who contributed to the Font Software.

PERMISSION & CONDITIONS
Permission is hereby granted, free of charge, to any person obtaining
a copy of the Font Software, to use, study, copy, merge, embed, modify,
redistribute, and sell modified and unmodified copies of the Font
Software, subject to the following conditions:

1) Neither the Font Software nor any of its individual components,
in Original or Modified Versions, may be sold by itself.

2) Original or Modified Versions of the Font Software may be bundled,
redistributed and/or sold with any software, provided that each copy
contains the above copyright notice and this license. These can be
included either as stand-alone text files, human-readable headers or
in the appropriate machine-readable metadata fields within text or
binary files as long as those fields can be easily viewed by the user.

3) No Modified Version of the Font Software may use the Reserved Font
Name(s) unless explicit written permission is granted by the corresponding
Copyright Holder. This restriction only applies to the primary font name as
presented to the users.

4) The name(s) of the Copyright Holder(s) or the Author(s) of the Font
Software shall not be used to promote, endorse or advertise any
Modified Version, except to acknowledge the contribution(s) of the
Copyright Holder(s) and the Author(s) or with their explicit written
permission.

5) The Font Software, modified or unmodified, in part or in whole,
must be distributed entirely under this license, and must not be
distributed under any other license. The requirement for fonts to
remain under this license does not apply to any document created
using the Font Software.

TERMINATION
This license becomes null and void if any of the above conditions are
not met.

DISCLAIMER
THE FONT SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO ANY WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT
OF COPYRIGHT, PATENT, TRADEMARK, OR OTHER RIGHT. IN NO EVENT SHALL THE
COPYRIGHT HOLDER BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY,
INCLUDING ANY GENERAL, SPECIAL, INDIRECT, INCIDENTAL, OR CONSEQUENTIAL
DAMAGES, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF THE USE OR INABILITY TO USE THE FONT SOFTWARE OR FROM
OTHER DEALINGS IN THE FONT SOFTWARE.
```

## Lucide (lucide-icons/lucide)

The UI icons in `apps/native/assets/icons/` (compiled into `dawsu-native`) are Lucide icons. Lucide is used under the ISC Licence; the text below is Lucide's `LICENSE`.

```
ISC License

Copyright (c) for portions of Lucide are held by Cole Bemis 2013-2022 as part of Feather (MIT). All other copyright (c) for Lucide are held by Lucide Contributors 2022.

Permission to use, copy, modify, and/or distribute this software for any purpose with or without fee is hereby granted, provided that the above copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
```

## Downloaded only when the user asks for drum separation (not shipped)

dawsu! does not include these files. **Playback → Separate drums (AI)…** downloads them into dawsu!'s app data folder, and `crates/dawsu-stems/src/lib.rs` / `crates/dawsu-stems/src/download.rs` (invoked from `crates/dawsu-application/src/stem_separation.rs`) refuse any file whose SHA-256 differs from the pinned one.

- **ONNX Runtime 1.22.0** (Microsoft, MIT Licence), from the official `Microsoft.ML.OnnxRuntime` NuGet package.
- **HT-Demucs ONNX model** `htdemucs_fp16weights.onnx`, from the Hugging Face repository `StemSplitio/htdemucs-onnx` at revision `d54ed9eb60e258ea82131c6ee14578628816456a`. That repository is marked MIT. It converts Meta's Demucs (facebookresearch/demucs, MIT code), whose README says the licence of the trained weights is not clear.

## Downloaded only when the user picks a free SoundFont (not shipped)

dawsu! does not include these files either. **Free SoundFonts** in the Keysounds instrument menu downloads them into dawsu!'s app data folder, and `crates/dawsu-application/src/free_soundfonts.rs` refuses any file whose SHA-256 differs from the pinned one.

- Four instruments of the [FreePats project](https://github.com/freepats), all public domain ([CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/)): **Upright Piano KW**, **Glass**, **Spanish Classical Guitar** and **Synthesizer Percussion**.

## osu! default sounds (ppy/osu-resources, optional `bundle-osu-defaults` feature)

When compiled with the default `bundle-osu-defaults` Cargo feature, dawsu! bundles 21 of osu!'s default sounds, unchanged: hitnormal, hitwhistle, hitfinish, hitclap, sliderslide, slidertick and sliderwhistle for the normal, soft and drum sets. They are isolated in [assets/osu-defaults-cc-by-nc/](assets/osu-defaults-cc-by-nc/), copied from [`osu.Game.Resources/Skins/Legacy/`](https://github.com/ppy/osu-resources/tree/46d344264e5938e168cfbbd2c8fab5f572ebeda4/osu.Game.Resources/Skins/Legacy) at tag `2026.1021.0` (commit `46d344264e5938e168cfbbd2c8fab5f572ebeda4`).

Copyright (c) ppy Pty Ltd and osu-resources contributors. Licensed under the [Creative Commons Attribution-NonCommercial 4.0 International](https://creativecommons.org/licenses/by-nc/4.0/) licence; the full text is in [assets/osu-defaults-cc-by-nc/LICENSE.txt](assets/osu-defaults-cc-by-nc/LICENSE.txt). They are provided as-is, with no warranty. These audio assets are licensed separately from dawsu!'s `GPL-3.0-or-later` source code and may be shared for non-commercial purposes only, so any build compiled with `bundle-osu-defaults` must not be sold. Build with `--no-default-features` to omit them and use synthesized in-memory fallbacks. This is not an endorsement by ppy.
