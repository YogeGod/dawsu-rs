---
name: verify-dawsu
description: Choose and interpret dawsu! handoff checks, audit corpus coverage and identify checks that need the running editor.
---

# Verify dawsu!

Run from the checkout root. See the [project rules](../../../AGENTS.md) for when to verify and the [build notes](../../../docs/DEVELOPMENT.md) for prerequisites.

## Choose the scope

- `node tools/verify-handoff.mjs --auto` checks the branch diff and working tree, including untracked files. It can start at the last verified commit on the branch. When that commit is still current and the tree is clean, only formatting runs.
- `node tools/verify-handoff.mjs` runs the full set, including workspace tests, the editor build, checks without default features and GUI Test Helper checks.

Read the selected packages and skip reasons in the output. The [script](../../../tools/verify-handoff.mjs) checks paths with `isRustAffectingPath`. Changes confined to `SKILL.md` files here run formatting and the Node suites. Even a Markdown file under `assets/osu-defaults-cc-by-nc/` triggers Rust checks. An empty diff without a recorded pass runs the full set.

When `affectedPackages` can narrow the tests, it includes `dawsu-test-support` and the changed packages. Production changes also pull in dependent packages. Workspace Clippy and feature checks still run, the editor build drops out, and helper tests depend on `touchesTestHelper`. In auto mode a failed format, Clippy or structure check stops later Rust steps.

- The script detects nextest. Force the runner with `--nextest` or `--no-nextest`.
- `--ui-only` skips formatting, Rust and Node tests. `--with-everyday` adds a reminder. Neither launches the editor.
- If a running Windows editor locks a shared build output, set `CARGO_TARGET_DIR` to a private target directory for this checkout.
- To isolate the [workspace structure tests](../../../tests/architecture/), run `cargo test -p dawsu-test-support --locked --test architecture --test busy_guard`. [Cargo registers both targets here](../../../crates/dawsu-test-support/Cargo.toml).

## Check what actually ran

Use a verified, nonempty directory of copied maps for `DAWSU_CORPUS`. Exclude links and live Songs folders. Check the [drum](../../../crates/dawsu-hitsounding/tests/drums.rs) and [sound set](../../../crates/dawsu-hitsounding/tests/sound_sets.rs) inputs before setting `DAWSU_DRUM_CORPUS`.

For a corpus audit, use `cargo test -p dawsu-hitsounding --locked -- --show-output` to see successful tests that printed a skip and returned early. Report the actual map count and missing inputs separately from runner totals. For snapshot preparation and lazer comparisons, follow the [oracle workflow](../osu-oracle-workflow/SKILL.md).

Separate [headless UI tests and workbench checks](../egui-kittest-smoke/SKILL.md) from live window, picker, save, export, playback and osu! import checks. For an audible change, use the [listening test](listening-test.md). Report the platform and copies exercised, observed counts, skips and first failure. Confirm a suspected existing failure on the base before attributing it to the base.
