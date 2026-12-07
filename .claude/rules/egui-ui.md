---
paths:
  - "apps/native/**"
---
- Mapset Overview rows paint directly each frame (no offscreen row textures, removed at owner request in R-OVX-REGIONS); cull and merge hit marks per pixel column so the paint stays cheap.
- `partition_point` binary-search viewport culling on all hit/bookmark/timing lanes.
- Plain osu! mapper labels: US spelling (`Color`/`Colors`); zero UI-system jargon (`pill`, `chip`, `popover`, `modal`, `Right Zone`); zero marketing filler (`seamless`, `supercharge`, `game-changer`); spell out colliding acronyms (`SB` = Slider Break or Storyboard, `SV` = Slider or Scroll Velocity).
- Strip Windows `\\?\` UNC prefixes before rendering paths.
- Cover new views with deterministic headless `egui_kittest` (`0.37.0`, `dt = 1/60 s`) in `apps/native/src/smoke_tests/`. Pixel snapshots (`max_failed_pixels <= 10`) start with plan PL-P5-03; none exist yet.