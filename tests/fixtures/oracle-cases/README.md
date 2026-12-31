# Hand-made lazer oracle cases

Small maps written for the lazer oracle, committed with their results in `tests/fixtures/lazer-oracle/oracle-cases/` (ADR 0039). They pin rules the save pack does not cover.

- `before-first-line.osu`: a slider before the first timing line, which plays at slider velocity 1 with the first red line's beat length.
- `at-red-and-green-pair.osu`: a slider exactly at a red line and a green line (x0.6) at the same time, where the green line wins.
- `after-red-following-green.osu`: a slider after a green line (x0.5), and one after a later red line, which resets the velocity to 1.
- `green-before-first-red.osu`: a slider before a green line placed before the first red line (velocity 1), and one after it (velocity 0.6 with the red line's beat length).
- `slider-node-long-entries.osu`: slider node entries with three to five parts, which lazer reads as the node's own index, volume and file name (`ConvertHitObjectParser.cs:127` and `:231-237`); one has a negative volume, read as 0.

The `raster-*.osu` files are the volume-curve rasterizer's outputs (plan P3-05 § 8.3 S2), not hand-edited: their curves are in `tests/crates/dawsu-hitsounding/common/mod.rs` (`raster_curve`) and their inputs in `tests/crates/dawsu-hitsounding/volume_raster.rs` (`raster_cases`), which checks that re-rasterizing gives these bytes and writes them when `DAWSU_WRITE_RASTER_CASES` is set. `rasterized_cases_play_curve_volumes_in_lazer` (`tests/crates/dawsu-hitsounding/oracle.rs`) checks that lazer plays the curve's volumes.

- `raster-ramp-circles.osu`: 8 circles under a ramp 100 -> 40; the rasterizer edits a mapper's green line and adds one line per volume change.
- `raster-slider-tail-mute.osu`: a slider whose tail reads a mapper's 5 % line inside the span; the head and body follow the curve, the tail stays at 5 %.
- `raster-red-in-span.osu`: a red line (70 %) in the middle of the span with a circle on it, which gets a green line on the red line's time.
- `raster-own-volume-circles.osu`: circles with their own volume (40 and 70 in the span, written; 3 % frozen; 40 after the span, left) and one that reads the line.
- `raster-before-first-red.osu`: two circles before the first red line with differing targets keep its 80 %; a circle on the first red line gets a green line 1 ms after it.

The rules are in "lazer facts for M2" in the design vault (`dawsu-rewrite/research/osu-rules/lazer-facts-for-m2.md`).
