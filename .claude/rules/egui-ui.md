---
paths:
  - "apps/native/**"
---
- Offscreen `egui::TextureHandle` caching with dirty-flag invalidation for Mapset Overview strips (<=0.2 ms CPU for 8 diffs).
- `partition_point` binary-search viewport culling on all hit/bookmark/timing lanes.
- Plain osu! mapper labels: US spelling (`Color`/`Colors`); zero UI-system jargon (`pill`, `chip`, `popover`, `modal`, `Right Zone`).
- Strip Windows `\\?\` UNC prefixes before rendering paths.
- Cover new views with deterministic headless `egui_kittest` (`0.37.0`, `dt = 1/60 s`, `max_failed_pixels <= 10`).