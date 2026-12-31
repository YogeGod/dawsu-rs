# Native tests

Mirror each component under `tests/native/<component>/`. The [VST3 host checks](vst3-host/host.rs) read [host.cpp](../../native/vst3-host/host.cpp). The Rust client includes them in its existing [test module](../crates/dawsu-audio-instruments/unit/host.rs) so they can compare the private protocol constants.

Run those checks with `cargo test -p dawsu-audio-instruments --locked host_cpp_`. Keep tests of the client itself with [dawsu-audio-instruments](../crates/dawsu-audio-instruments/).
