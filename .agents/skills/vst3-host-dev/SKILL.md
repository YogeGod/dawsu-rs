---
name: vst3-host-dev
description: Building, modifying, and testing native/vst3-host (dawsu_vst3_host.exe) and its Protocol v4 (DVH4) Rust counterpart in crates/dawsu-audio-instruments: Steinberg VST 3 SDK setup, CMake/MSVC builds, SHM struct alignment, offline/realtime DSP rules, Win32 z-order safety, and --scan/--host checks.
---

# VST3 Host Sidecar Development (`native/vst3-host`)

Authoritative sources live in `native/vst3-host/CMakeLists.txt`, `native/vst3-host/host.cpp`, `crates/dawsu-audio-instruments/src/host.rs`, `crates/dawsu-audio-instruments/src/shm.rs`, and `.github/workflows/release.yml`. One `dawsu_vst3_host.exe` process hosts one VST3 instrument or effect so plugin crashes stay isolated.

## 1. Obtain the pinned Steinberg VST 3 SDK and build (Windows MSVC)

Pinned SDK tag in `.github/workflows/release.yml`: **`v3.8.1_build_84`** (MIT-licensed, no JUCE).

1. Clone the pinned SDK (outside the repo, in a local cache folder) and initialize only the 4 required submodules:
   ```
   git clone --depth 1 --branch v3.8.1_build_84 https://github.com/steinbergmedia/vst3sdk.git <vst3sdk-dir>
   git -C <vst3sdk-dir> submodule update --init --depth 1 base pluginterfaces public.sdk cmake
   ```
2. Configure with **forward slashes** in `VST3_SDK_ROOT` (CMake 4.x treats backslashes like `\a` inside `try_compile` scratch projects as escape sequences):
   ```
   cmake -S native/vst3-host -B native/vst3-host/build -DVST3_SDK_ROOT=<forward-slash-vst3sdk-dir>
   ```
   To use Ninja instead of the default MSVC multi-config generator, add `-G Ninja -DCMAKE_BUILD_TYPE=Release` from an x64 Developer Command Prompt; note that `.github/workflows/release.yml` and `tools/package-release.ps1` expect the multi-config output path `native/vst3-host/build/Release/dawsu_vst3_host.exe`.
3. Build Release:
   ```
   cmake --build native/vst3-host/build --config Release
   ```
4. Confirm `native/vst3-host/build/Release/dawsu_vst3_host.exe` exists.

**Done when:** CMake configures and builds with zero errors and produces `native/vst3-host/build/Release/dawsu_vst3_host.exe`.

## 2. Protocol v4 (`DVH4`) C++ ↔ Rust ABI parity checklist

Update `native/vst3-host/host.cpp` and `crates/dawsu-audio-instruments/src/{host,shm}.rs` together whenever touching shared memory or control commands:

1. **Constants:** `Magic` / `PROTOCOL_MAGIC = 0x34485644` (`"DVH4"`), `Protocol` / `PROTOCOL_VERSION = 4`, `MaxEvents = 1024`, `MaxFrames = 4096`.
2. **Flags & restart masks:** `SHM_FLAG_HAS_AUDIO_IN` (`1 << 0`), `SHM_FLAG_BYPASSED` (`1 << 1`), `CTX_FLAG_*` (`Vst::ProcessContext::StatesAndFlags`), and `RESTART_*` (`Vst::RestartFlags`).
3. **Exact `#[repr(C)]` struct layout & alignment:**
   - `ShmEvent`: `int32 offset`, `uint8 status, data1, data2, pad`.
   - `ShmProcessContext`: `stateFlags`, `timeSigNum`, `timeSigDen`, `pad`, `sampleRate`, `tempo`, `projectTimeSamples`, `projectTimeMusic`, `barPositionMusic`, `cycleStartMusic`, `cycleEndMusic`.
   - `Shm` / `ShmBlock`: `magic`, `version`, `frames`, `eventCount`, atomics (`requestSeq`, `doneSeq`, `status`, `flags`, `latencySamples`, `tailSamples`, `restartFlags`), `reserved`, `context`, `events[1024]`, `inLeft[4096]`, `inRight[4096]`, `left[4096]`, `right[4096]`.
4. **Win32 IPC names:** shared mapping `Local\<name>`, request event `Local\<name>-req`, completion event `Local\<name>-done`.
5. **Rust unsafe rule (`shm.rs`):** Access `ShmBlock` fields strictly through raw pointers (`&raw mut` / `&raw const`, or `std::ptr::addr_of_mut!` / `addr_of!`); never create `&mut ShmBlock` over cross-process shared memory or hold `&*ptr` across `&mut *ptr`.
6. **Control pipe (`<id>\t<cmd>` → `<id>\t<reply>`):** `SHOW`, `HIDE`, `LOWER`, `OWNER\t<hwnd>` (no-op), `TOPMOST\t<0|1>`, `GETSTATE`, `SETSTATE\t<b64>`, `NOTENAMES`, `SET_BYPASS\t<0|1>`, `RENDER\t...` (`--offline` only), `QUIT`.

## 3. Critical runtime, DSP, and Win32 invariants

- **Offline vs realtime `processMode`:** `Steinberg::Vst::ProcessData` defaults `processMode` to `kRealtime` (`0`). Set `data.processMode = offline ? kOffline : kRealtime` on **every** `process()` call (both `Render()` and live/offline `Process()`) so DFD samplers (GGD/Cradle) do not fall back to async disk streaming during offline bounce.
- **Latency/tail synchronization:** Call `RefreshLatencyAndTail()` only while holding `processLock` and while the component is active (never unlocked on the audio thread against `SetState`).
- **Non-finite sanitization:** Sanitize `NaN`/`Inf` to `0.0f` on every audio output channel, including inside `hardBypassFallback` (never raw `memcpy` unsanitized input to output).
- **No cross-process `GWLP_HWNDPARENT`:** Keep `OWNER` as a Protocol v4 no-op in `host.cpp` and never send `OWNER` from `Vst3Manager`. Setting `GWLP_HWNDPARENT` across processes attaches Win32 input queues and deadlocks `SHOW`/`LOWER`/`HIDE` against `dawsu-native`'s blocked UI thread (15 s control timeout). Use `HWND_TOPMOST`/`HWND_NOTOPMOST`, `LOWER`, and `SW_RESTORE` for minimized windows.
- **Error preservation (`host.rs` / `vst3.rs`):** Avoid double-wrapping `HostError::Crashed` after a timeout kills the child, and propagate `HostError::Crashed` from `set_topmost` before issuing `show()`.

## 4. Smoke checks and Rust test verification

1. **Rust protocol, SHM, scanner, and host error tests:**
   ```
   cargo test -p dawsu-audio-instruments --locked
   cargo test -p dawsu-application --locked vst3
   ```
2. **CLI scan smoke check (on a local `.vst3` bundle, read-only):**
   ```
   native/vst3-host/build/Release/dawsu_vst3_host.exe --scan "<path-to-plugin.vst3>"
   ```
   Expect exit `0` and one `CLASS\t<uid>\t<name>\t<vendor>\t<subcategories>` line per instrument/effect class.
3. **Host startup check (optional manual check):** `--host <shm-name> <parent-pid> <plugin.vst3> [<uid>] [--offline] [--sample-rate <hz>]` prints `READY\t<name>\t4` (or `ERROR\t<msg>`) on stdout and exits cleanly on `<id>\tQUIT`.

**Done when:** `dawsu_vst3_host.exe` builds cleanly in Release, all C++ ↔ Rust Protocol v4 invariants are verified in lockstep, `--scan` succeeds when a local plugin is available, and `cargo test -p dawsu-audio-instruments --locked` + `cargo test -p dawsu-application --locked vst3` pass.
