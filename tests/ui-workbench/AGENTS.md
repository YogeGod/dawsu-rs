# dawsu-ui-workbench

Zero-audio visual fixture harness for `dawsu-native` (Layer 7 dev tool): launches deterministic editor fixtures across viewport presets (`1280×720`, `1600×900`, `1920×1080`) and DPI zoom levels (`1.0`–`2.0`), with optional `egui_mcp` inspection (`--features inspection`).

- Depend only on `dawsu-foundation`, `dawsu-application`, `dawsu-native` (workspace boundary enforced by `tests/architecture/architecture.rs`), and `eframe` (matching `apps/gui`'s `eframe` 0.37 minor version).
- Keep fixtures deterministic, self-contained, and zero-audio; never place production editor logic or user persistence here.
- Put workbench unit tests in `tests/ui-workbench/unit/`, mirroring `src/`.
- Run locally with `cargo run -p dawsu-ui-workbench` (or `EGUI_INSPECTION=1 cargo run -p dawsu-ui-workbench --features inspection` for `127.0.0.1:5719` inspection).
- Keep default features independent of `dawsu-native` `--no-default-features` verification (the handoff gate checks `dawsu-native --no-default-features` directly).
