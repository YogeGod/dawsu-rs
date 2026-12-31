# Verify dawsu!

Run from the checkout root. See the [project rules](../../AGENTS.md) for when to verify and the [build notes](../DEVELOPMENT.md) for prerequisites.

## Find a test

All tests live under [tests/](../../tests/). Look in [apps/gui](../../tests/apps/gui/) or [crates](../../tests/crates/) for a package's tests and fixtures. Unit tests mirror the source tree under `unit/`. Run them through the owning package, for example `cargo test -p dawsu-application --locked`. Each integration target needs a `[[test]]` entry in that package's manifest.

Tool tests mirror `tools/` under [tests/tools/](../../tests/tools/). Run individual suites from the repository root with `node --test tests/tools/report-relay/relay.test.mjs` or `python -B tests/tools/play-rules/test_play_rules.py`.

## Choose the scope

- `node tools/verify-handoff.mjs --auto` checks the branch diff and working tree, including untracked files. It can start at the last verified commit on the branch. When that commit is still current and the tree is clean, only formatting runs.
- `node tools/verify-handoff.mjs` runs the full set, including workspace tests, the editor build, checks without default features and GUI Test Helper checks.

Read the selected packages and skip reasons in the output. The [script](../../tools/verify-handoff.mjs) checks paths with `isRustAffectingPath`. Changes confined to guides in `docs/testing/` run formatting and the Node suites. The Test Helper template in `tools/test-helper/` triggers Rust checks because a test embeds it. Even a Markdown file under `assets/osu-defaults-cc-by-nc/` triggers Rust checks. An empty diff without a recorded pass runs the full set.

When `affectedPackages` can narrow the tests, it includes `dawsu-test-support` and the changed packages. Production changes also pull in dependent packages. Workspace Clippy and feature checks still run, the editor build drops out, and helper tests depend on `touchesTestHelper`. In auto mode a failed format, Clippy or structure check stops later Rust steps.

- The script detects nextest. Force the runner with `--nextest` or `--no-nextest`.
- `--ui-only` skips formatting, Rust and Node tests. `--with-everyday` adds a reminder. Neither launches the editor.
- If a running Windows editor locks a shared build output, set `CARGO_TARGET_DIR` to a private target directory for this checkout.
- Run `cargo test -p dawsu-test-support --locked` for all [workspace structure tests](../../tests/architecture/), including the unit test layout check in the library.

## Check what actually ran

Use a verified, nonempty directory of copied maps for `DAWSU_CORPUS`. Exclude links and live Songs folders. Check the [drum](../../tests/crates/dawsu-hitsounding/drums.rs) and [sound set](../../tests/crates/dawsu-hitsounding/sound_sets.rs) inputs before setting `DAWSU_DRUM_CORPUS`.

For a corpus audit, use `cargo test -p dawsu-hitsounding --locked -- --show-output` to see successful tests that printed a skip and returned early. Report the actual map count and missing inputs separately from runner totals. For snapshot preparation and lazer comparisons, follow the [oracle workflow](oracles.md).

Separate [headless UI tests and workbench checks](ui.md) from live window, picker, save, export, playback and osu! import checks. For an audible change, use the [listening test](listening-test.md). Report the platform and copies exercised, observed counts, skips and first failure. Confirm a suspected existing failure on the base before attributing it to the base.
