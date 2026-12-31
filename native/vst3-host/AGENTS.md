# vst3-host (`native/vst3-host`)

Isolated C++17 VST3 instrument & effect host sidecar (`dawsu_vst3_host.exe`, Protocol v4 `DVH4`, Steinberg VST 3 SDK `v3.8.1_build_84`, no JUCE). One process hosts one plugin so plugin crashes stay isolated.

- Build on Windows (MSVC + CMake): `cmake -S native/vst3-host -B native/vst3-host/build -DVST3_SDK_ROOT=<forward-slash-path>` then `cmake --build native/vst3-host/build --config Release` (produces `native/vst3-host/build/Release/dawsu_vst3_host.exe`). Always pass forward slashes for `VST3_SDK_ROOT` under CMake 4.x.
- Keep `Shm`, `ShmEvent`, `ShmProcessContext`, magic (`DVH4`), flags, and stdin/stdout commands in exact lockstep with `crates/dawsu-audio-instruments/src/{host,shm}.rs`.
- Win32 UI safety: keep `OWNER` as a Protocol v4 no-op — never call `SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, owner)` across processes (attaches input queues and deadlocks `SHOW`/`LOWER`/`HIDE` against `dawsu-native`'s UI thread). Use `HWND_TOPMOST`/`HWND_NOTOPMOST`, `LOWER`, and `SW_RESTORE`.
- Audio/DSP safety: set `data.processMode = kOffline` for offline bounce (`--offline`); run `RefreshLatencyAndTail()` under `processLock` while active; sanitize `NaN`/`Inf` to `0.0f` on both processed output and `hardBypassFallback`.
- Keep checks of the C++ host under `tests/native/vst3-host/`. Its source checks run in the Rust client's host test module.
- Smoke check built binary with `--scan <plugin.vst3>` and verify Rust-side host tests with `cargo test -p dawsu-audio-instruments --locked`.
