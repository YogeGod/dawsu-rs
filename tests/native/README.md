# Native tests

There are currently no automated tests for the native components. Put future tests in `tests/native/<component>/`, matching the directory under `native/`. For example, C++ tests for the [VST3 host](../../native/vst3-host/AGENTS.md) belong in `tests/native/vst3-host/`.

Keep Rust tests for the host client with [dawsu-audio-instruments](../crates/dawsu-audio-instruments/).
