# Mockup gallery

The mockup gallery renders the real dawsu! window (`Native::draw_ui`) headless into PNG files.
A mockup can also draw new UI on top of the real app with the real colors (`theme::palette()`).
Use it to put a picture in a plan that matches what will ship.

The code is in `tests/apps/gui/unit/mockups/` and is test-only (`#[cfg(test)]`): no release build has it.

## Run it

```sh
DAWSU_MOCKUP=all cargo test -p dawsu-native --lib mockups -- --ignored --nocapture       # every mockup
DAWSU_MOCKUP=overview cargo test -p dawsu-native --lib mockups -- --ignored --nocapture  # one mockup by name
DAWSU_MOCKUP=overview,overview-integrity cargo test -p dawsu-native --lib mockups -- --ignored --nocapture
```

PowerShell: `$env:DAWSU_MOCKUP = "all"; cargo test -p dawsu-native --lib mockups -- --ignored --nocapture; Remove-Item Env:DAWSU_MOCKUP`.
`--nocapture` shows the `saved <path> 1600x900` line for each PNG.
A normal test run leaves the mockup tests out (`#[ignore]`). Without `DAWSU_MOCKUP` they write nothing.
A name that matches no mockup (a typo) fails the run and lists the valid names.

The PNGs go to `target/mockups/<name>.png` in the workspace (gitignored).

## Add a mockup (5 steps)

1. In `tests/apps/gui/unit/mockups/examples.rs`, add
   `pub(crate) const MY_THING: Mockup = Mockup { name: "my-thing", size: SIZE, setup: my_thing, overlay: None };`
   and add `&MY_THING` to `ALL`. `name` is the kebab-case PNG file name and `DAWSU_MOCKUP` value;
   `SIZE` is 1600x900.
2. Write its `setup: fn(&mut Harness<'static, Native>)`. Drive the real app with the smoke test
   helpers: `harness::open_practice`, `open_copied_map_to_overview`, `click_menu_item`, `step_until`.
   Put any map you write under `harness::data_root_path()`, so no user path shows in the image.
3. For UI that does not exist yet, set `overlay: Some(my_overlay)`. The overlay is a
   `fn(&mut egui::Ui, &Native)` that runs after the app every frame. Call
   `examples::overlay_area(ui, "id", rect, |ui| ...)` (`rect` in PNG pixels) and use `theme::palette()` colors and
   `theme::semibold` fonts. Leave `overlay: None` to show the app as it is.
4. In `tests/apps/gui/unit/mockups/mod.rs`, add
   `#[test] #[ignore = "makes a picture, checks nothing"] fn render_mockup_my_thing() { render_to_gallery(&examples::MY_THING); }`.
   The `render_` name keeps it in the serialized nextest `gpu` group.
5. Run `DAWSU_MOCKUP=my-thing cargo test -p dawsu-native --lib mockups -- --ignored --nocapture` and open
   `target/mockups/my-thing.png`.

## Use the PNG in a plan

- `/plan-doc`: copy the PNG to `docs/plans/img/<plan-id>-<name>.png` and link it in the plan
  with `![what it shows](img/<plan-id>-<name>.png)`. Never link into `target/`: it is not committed.
- For a visual choice, vary one detail at a time and label the alternatives at equal scale. Copy the PNG to `docs/plans/img/` (agents may not read `target/`),
  then show it to the owner before the question popup opens. For two options,
  make one mockup per option (`my-thing-a`, `my-thing-b`) and render both in one run.
- When the feature ships, delete its overlay. The same mockup then shows the real UI.

The headless app has no audio device and no VST3 scan, so the status bar says "Audio unavailable".
