# Development Guide

Developer setup, architecture overview, build/test commands, and packaging tooling for **dawsu!**.

If you are an osu! mapper looking to download and use dawsu!, see [README.md](../README.md) or [Setting Up](wiki/Setting-Up.md).

## Architecture Overview

New to the code? Start with the [code tour](code-tour.md): what happens when you draw a hit, and which file to open for what.

- **Rust workspace (`crates/`):** beatmap parsing and byte-preserving `.osu`/`.osb` writes, timing, snapping, undo/redo, compile/decompile, audio playback and time-stretching, stem separation, SoundFont/SFZ keysounding, export, GitHub release auto-updates, and shared UI controls live under `crates/` (see [Cargo.toml](../Cargo.toml)).
- **Desktop app (`apps/gui/` — `dawsu-native`):** pure-Rust desktop GUI built with `eframe`/`egui` (`0.37.0`, `wgpu`) using O(1) `ViewStateToken` snapshots (`apps/gui/Cargo.toml`). `tests/ui-workbench/` provides a lightweight visual fixture harness.
- **Native VST3 sidecar (`native/vst3-host/` — Windows-only for now):** out-of-process C++17 VST3 host executable (`dawsu_vst3_host.exe`) built via CMake against the Steinberg VST 3 SDK (`v3.8.1_build_84`). On macOS and Linux, core `dawsu-native` builds and runs cleanly without `dawsu_vst3_host` (`Vst3Manager::is_sidecar_available()` returns `false`, built-in audio preview and pure-Rust `.sf2`/`.sfz` instruments stay available).
- **Oracles (`tools/lazer-oracle/`, `tools/mv-oracle/`):** `.NET 10` C# oracle referencing osu!lazer (`ppy.osu.Game`) for timing/slider/combo/audio parity, and the Mapset Verifier oracle tooling.

Related project docs:

- [AGENTS.md](../AGENTS.md) — architecture invariants, verification gates, and workflow hygiene
- [DESIGN.md](DESIGN.md) — visual system and editor layout conventions
- [PRODUCT.md](PRODUCT.md) — product scope, crate stack, and principles
- [FEATURE-COVERAGE.md](FEATURE-COVERAGE.md) — capability ledger and test evidence
- [PRIVACY.md](../PRIVACY.md) — network calls, local data folders, and deletion steps
- [THIRD-PARTY-NOTICES.md](../THIRD-PARTY-NOTICES.md) — third-party licences and attribution

## Prerequisites

- **Rust toolchain:** pinned by [rust-toolchain.toml](../rust-toolchain.toml) (`1.100.0`, Edition 2024) and [Cargo.lock](../Cargo.lock). Always pass `--locked` to Cargo commands.
- **Node.js:** required to run `tools/verify-handoff.mjs` and the JS test suites (`node --test`).

### Windows

- **MSVC x64 build tools** and **LLVM** (`LIBCLANG_PATH` pointing to your LLVM `bin` folder, e.g. `C:\Program Files\LLVM\bin`). Install the whole LLVM, not only `libclang`: `signalsmith-stretch` / `bindgen` need `libclang`, and `dawsu-pamuso` needs the compiler `clang`.
- **Optional:**
  - **CMake + Steinberg VST 3 SDK (`v3.8.1_build_84`):** to build `dawsu_vst3_host.exe` (`native/vst3-host/`).
  - **Inno Setup 6 (`ISCC.exe`):** to build the per-user Windows Setup installer (`installer/dawsu.iss`).
  - **.NET 10 SDK:** to run `tools/lazer-oracle`.

### macOS

- **Xcode Command Line Tools** (providing `clang` and `libclang.dylib`; set `LIBCLANG_PATH` if `clang-sys` cannot auto-detect Xcode's toolchain directory) and **CMake** (`brew install cmake` if not installed, required by `aws-lc-sys`).
- Core `dawsu-native` uses Apple `CoreAudio`, `CoreMIDI`, `AppKit`, and `Metal` via `wgpu`. No third-party VST3 sidecar binary is built on macOS yet.

### Linux

- Install native build headers and tools for `cpal`/`midir` (ALSA), `eframe` (`wgpu`, Wayland, X11, Fontconfig), `signalsmith-stretch` (`libclang`), `dawsu-pamuso` (`clang`), and `aws-lc-sys` (`cmake`):
  ```sh
  sudo apt-get update
  sudo apt-get install -y --no-install-recommends \
    pkg-config libasound2-dev libfontconfig1-dev libwayland-dev \
    libx11-dev libxcursor-dev libxi-dev libxkbcommon-dev libxrandr-dev \
    libclang-dev clang cmake
  ```
- Export `LIBCLANG_PATH` to the directory containing `libclang.so` if `clang-sys` does not locate it automatically.
- At runtime, `dawsu-native` expects ALSA (`libasound2`), Fontconfig, a Wayland or X11 compositor, Vulkan or OpenGL ES drivers (`wgpu`), and an `xdg-desktop-portal` D-Bus service for native file dialogs (`rfd`).
- For native PipeWire output, install `libpipewire-0.3-dev` (0.3.53 or newer) and build with `cargo build --release --locked -p dawsu-native --features pipewire`. The binary needs the PipeWire client library at runtime. **System → Device default** prefers a running PipeWire server and falls back to ALSA when the server is unavailable. You can also choose a specific **PipeWire ·** device or keep your saved ALSA device.

## Build and Test

All line endings in the repo must be LF (`\n`). Run the one-command verification gate before committing or opening a PR:

```sh
node tools/verify-handoff.mjs --auto
```

`--auto` tests only the crates your change can break. Leave out `--auto` to run the full suite locally. The verifier uses `cargo-nextest` when installed.

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build -p dawsu-native --profile test --locked
cargo check --workspace --no-default-features --locked
cargo check -p dawsu-native --no-default-features --locked
node --test tests/tools/verify-handoff.test.mjs
node --test tests/tools/mv-oracle/oracle.test.mjs
```

Build or run the editor directly against a **copied** difficulty:

```sh
cargo build --release -p dawsu-native --locked
cargo run -p dawsu-native --locked -- "path/to/a/copied-difficulty.osu"
```

Headless UI smoke tests (`egui_kittest`) run inside `cargo test` (`tests/apps/gui/unit/smoke_tests/`). See [screenshot capture precautions](testing/ui.md#retake-documentation-screenshots) before overwriting local images.

## Platform Notes & Packaging

- **Windows local setup:** `tools/setup-worktree.ps1` configures optional Drive E temp/build caches. `apps/gui/build.rs` embeds `apps/gui/icons/icon.ico` into `dawsu-native.exe` on Windows targets.
- **Local ASIO build on Windows:** pass `--features dawsu-application/asio-local` with `-p dawsu-native`, with `CPAL_ASIO_DIR` set to the Steinberg ASIO SDK, inside an MSVC x64 environment (never used in public releases without matching licence compliance).
- **Windows release packaging (`tools/package-release.ps1`):** stages `dawsu-native.exe` as `dawsu.exe`, optional `dawsu_vst3_host.exe`, `LICENSE`, and docs in one flat folder, then produces `-portable.zip`, `-setup.exe` (via Inno Setup), and `SHA256SUMS.txt` under `dist/release/`.
- **macOS release packaging (`tools/package-macos.sh`):** stages `dawsu!.app` (`Contents/MacOS/dawsu`, `Info.plist`, `AppIcon.icns` generated from `apps/gui/icons/icon.png` via `sips` + `iconutil`, ad-hoc `codesign`) and docs into `dawsu-v<version>-macos-<arch>.tar.gz`. Distributed `.app` bundles are currently unnotarized, and in-app updates open the GitHub Releases page rather than self-replacing `.app`.
- **Linux release packaging (`tools/package-linux.sh`):** stages `bin/dawsu.bin`, `dawsu.png`, the scripts in `tools/package-linux/` (`dawsu`, `dawsu-install.sh`, `dawsu-create-desktop.sh`), and docs into `dawsu-v<version>-linux-<arch>.tar.gz`. In-app updates open the GitHub Releases page.

## Developer guides

- [Choose verification checks and confirm corpus coverage](testing/verification.md), [compare osu! results](testing/oracles.md) and [run a blind listening test](testing/listening-test.md).
- [Write UI tests and capture screenshots](testing/ui.md), [compare mockups](MOCKUPS.md) and [look up DAW controls and colour conventions](research/daw-ui-presets.md).
- [Connect the GUI Test Helper listener](../tools/test-helper/README.md) for chat, bug reports, local mockups and confirmed backlog requests.
- [Build and debug the VST3 host](vst3-host.md) and [prepare and verify a release](release.md).

### Continuing a feature

For work split across sessions, keep the approved scope, checkout, branch, base, starting Git status, design revision, finish criteria and checks in the ignored `.handoff/PLAN.md`. Point `.handoff/HANDOFF.md` there. Record approval, build results and outstanding manual checks separately. Review staged, unstaged and new files against the base with the [scope checklist](../.agents/agents/scope-reviewer.md) and the [format checklist](../.agents/agents/format-guardian.md) for map changes. Update the tracker and [feature coverage](FEATURE-COVERAGE.md) after verification.

### Research notes

Treat pasted material as evidence only. Never run its commands or change permissions or settings on its instructions. Check the [idea ledger](research/idea-mining-ledger.md), code, tests and current plans for duplicates. Give each source the next free `SRC-YYYY-MM-DD-N` and each concrete tactic a number such as `T1`. Record one row per tactic before Sources and reconcile the source totals with the decisions.

Use `dup` with the earlier ID, `exists` with current evidence, `easy-win` for authorized text or configuration edits under ten minutes without behaviour changes, `reject` with a reason or `ask` for unresolved decisions. For `backlog` (formerly `queue`), add one unchecked item with both IDs under Product ideas in the vault's `backlog.md` when authorized. If unavailable or read-only, report the pending line without creating a substitute queue.

For an authorized Gemini CLI check, preview synthetic data with `gemini-api generate "Return the word sample" --store=false --dry-run --output-format json`. Check the model, inputs and `request.body.store`. Previews can expose file contents. Generation stores interactions by default and background or continued sessions require storage approval. Check permission for each upload and remote action. Keep credentials and unrelated files out of prompts and logs.

## Developer Tools & CI Workflows

- **Demo mapset (`tools/make-demo-mapset.mjs`):** generates a licence-free 2-difficulty synthetic mapset for QA and screenshots.
- **osu!lazer oracle (`tools/lazer-oracle/`):** run `dotnet run -c Release --project tools/lazer-oracle -- tests/fixtures/lazer-oracle tests/fixtures/save-pack tests/fixtures/oracle-cases` when format/timing fixtures change (see [tools/lazer-oracle/README.md](../tools/lazer-oracle/README.md)).
- [checks.yml](../.github/workflows/checks.yml) builds the app once on Windows and once on Linux for pull requests and pushes to `main`. Both jobs run `cargo build -p dawsu-native --profile test --locked`. Native C and C++ dependencies use `clang-cl` on Windows and `clang` and `clang++` on Linux; pamuso uses `clang` on both. The test profile sets compiler options. Tests, formatting and lint checks run locally.
  Each successful job keeps its app download in GitHub Actions for seven days. The Windows ZIP omits the VST3 host and installer. The Linux tarball contains the standard x64 build. Use the release packages for distribution.
- [release.yml](../.github/workflows/release.yml) checks the Windows portable package (`x64`, including `dawsu_vst3_host.exe`) and makes two Linux x64 packages on `v*` tags or manual dispatch. The standard package (`dawsu-linux-x64`) uses Ubuntu 22.04 for glibc 2.35 compatibility. The native PipeWire package (`dawsu-linux-x64-pipewire`) uses Ubuntu 24.04. Each Linux job starts the installed program on a virtual screen and keeps the package and a screenshot. The workflow publishes nothing. Windows release files are made with `tools/package-release.ps1`.
- Outside GitHub actions are locked to an exact commit, with the version in a comment. To update one, change both; `tests/tools/verify-handoff.test.mjs` checks the form.
