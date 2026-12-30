---
name: vst3-host-dev
description: Build and test the Windows VST3 sidecar or trace its Rust protocol and editor integration.
---

# Work on the VST3 host

Follow [AGENTS.md](../../../AGENTS.md) and the rules for the [native host](../../../native/vst3-host/AGENTS.md), [Rust client](../../../crates/dawsu-audio-instruments/AGENTS.md) and [VST3 manager](../../../crates/dawsu-vst3/AGENTS.md). Run commands from the checkout root.

## Build the Windows sidecar

Use x64 MSVC and [CMake 3.22 or newer](../../../native/vst3-host/CMakeLists.txt). Set `$sdkTag` to `VST3_SDK_TAG` from the [Windows release job](../../../.github/workflows/release.yml) and `$sdk` to an absolute path outside the repo with forward slashes. For a new SDK checkout run both commands.

```powershell
git clone --depth 1 --branch "$sdkTag" https://github.com/steinbergmedia/vst3sdk.git "$sdk"
if ($LASTEXITCODE) { throw "VST3 SDK checkout failed" }
git -C "$sdk" submodule update --init --depth 1 base pluginterfaces public.sdk cmake
if ($LASTEXITCODE) { throw "VST3 SDK submodule setup failed" }
```

With the Visual Studio generator, check each CMake exit code before using the executable. A failed rebuild can leave the previous host in place.

```powershell
cmake -S native/vst3-host -B native/vst3-host/build "-DVST3_SDK_ROOT=$sdk"
if ($LASTEXITCODE) { throw "VST3 host configuration failed" }
cmake --build native/vst3-host/build --config Release
if ($LASTEXITCODE) { throw "VST3 host build failed" }
if (-not (Test-Path -LiteralPath native/vst3-host/build/Release/dawsu_vst3_host.exe -PathType Leaf)) {
    throw "dawsu_vst3_host.exe was not produced"
}
```

For single-configuration Ninja use a separate build directory, add `-G Ninja -DCMAKE_BUILD_TYPE=Release` at configuration and look directly in that directory. For distribution follow [release-dawsu](../release-dawsu/SKILL.md) to stage and hash the exact host.

## Trace a failure

- For startup or audio failures compare [host.cpp](../../../native/vst3-host/host.cpp) with the protocol constants and `ShmBlock` in [host.rs](../../../crates/dawsu-audio-instruments/src/host.rs). Check magic, version, field offsets, padding, flags and buffer capacities. Trace mapping and atomic sequence counters in [shm.rs](../../../crates/dawsu-audio-instruments/src/shm.rs).
- For control failures compare command IDs, tab-separated arguments, replies and timeout errors with `host.rs`. Trace editor calls in [manager.rs](../../../crates/dawsu-vst3/src/manager.rs). A crash during `set_topmost` must reach the caller before `show`.
- For discovery failures compare the native scan output with [scanner.rs](../../../crates/dawsu-audio-instruments/src/scanner.rs). Check whether the manager used cached metadata or actually invoked the sidecar.

## Verify the affected paths

```powershell
cargo test -p dawsu-audio-instruments -p dawsu-vst3 --locked
```

For [application integration](../../../crates/dawsu-application/src/vst3.rs) also run `cargo test -p dawsu-application --locked vst3`. Report live checks separately from Rust tests.

Set `$plugin` to a trusted local instrument or effect bundle. Scanning loads plug-in code.

```powershell
& ./native/vst3-host/build/Release/dawsu_vst3_host.exe --scan "$plugin"
```

Expect exit 0 and a tab-separated `CLASS` row with UID, name, vendor and subcategories for each supported class. Exit 0 with no rows means no supported class was reported. Module load failure prints `ERROR` and exits 2.

For live startup use `HostSession::spawn` through the application or a harness. It creates `Local\<name>`, `Local\<name>-req` and `Local\<name>-done` before launching `--host` with the parent PID and plug-in path. An invented name fails before plug-in loading. Verify `READY\t<plugin name>\t4`, exercise the changed operation and close with `<id>\tQUIT`. Use an offline session for `RENDER`.
