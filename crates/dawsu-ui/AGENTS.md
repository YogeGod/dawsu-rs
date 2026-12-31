# dawsu-ui

- Keep shared controls, shapes, palette, contrast and layout helpers independent of the desktop app. The only dependency is egui.
- Test this crate on its own with `cargo test -p dawsu-ui --locked` so desktop features cannot hide an accidental dependency.
- Use `theme::palette()` for the current palette and `theme::with_palette` for temporary overrides. Keep the global and thread-local state together in this crate.
- Keep bundled fonts, icon integration, checkbox styling that needs experimental egui features, scheme editing and file access in `apps/gui`.
- Keep unit tests and their test helpers in `tests/crates/dawsu-ui/unit/`. Tests that need desktop assets or application state belong in the GUI.
