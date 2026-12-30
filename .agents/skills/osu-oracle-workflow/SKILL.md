---
name: osu-oracle-workflow
description: Check osu!lazer map and audio parity, update oracle cases and pins, or compare writes with Mapset Verifier.
---

# Compare dawsu! with osu! tools

Run from the checkout root. Follow the [project](../../../AGENTS.md) and [hitsounding](../../../crates/dawsu-hitsounding/AGENTS.md) rules for coverage. Use the SDK specified in [LazerOracle.csproj](../../../tools/lazer-oracle/LazerOracle.csproj).

**Check the destination before generating results.** [Program.cs](../../../tools/lazer-oracle/Program.cs) stages JSON, deletes the entire previous output directory and moves the staged tree into place. Keep inputs separate and preserve local edits. For a comparison alone, run the Rust tests against existing snapshots.

## Map cases

- For a rule missing from the save pack, copy the header from [before-first-line.osu](../../../tests/fixtures/oracle-cases/before-first-line.osu) and isolate one behavior. Preserve CRLF. [Git attributes](../../../.gitattributes) keep exact bytes and [oracle_result](../../../crates/dawsu-test-support/src/lib.rs) checks the raw input hash.
- For `raster-*.osu`, edit `raster_curve` in [common/mod.rs](../../../crates/dawsu-hitsounding/tests/common/mod.rs), the timing and objects in [volume_raster.rs](../../../crates/dawsu-hitsounding/tests/volume_raster.rs), and the expected kept sounds and covered count in [oracle.rs](../../../crates/dawsu-hitsounding/tests/oracle.rs). Use the same name throughout. Update both raster count assertions.
- For either kind, update the total case count in `the_hand_made_slider_velocity_cases_match_lazer` and the [case catalog](../../../tests/fixtures/oracle-cases/README.md).

To write raster maps, set `DAWSU_WRITE_RASTER_CASES=1` only for the following command. Any value enables writing, including `0`. Unset it before checking the bytes.

```
cargo test -p dawsu-hitsounding --locked --test volume_raster rasterizer_output_matches_committed_oracle_inputs
```

Regenerate after any input byte change. Supply **both** input folders together to retain both groups. Inspect changed and newly generated JSON, then check the consumers.

```
dotnet run -c Release --project tools/lazer-oracle -- tests/fixtures/lazer-oracle tests/fixtures/save-pack tests/fixtures/oracle-cases
cargo test -p dawsu-hitsounding --locked --test oracle --test volume_raster --test generate
```

## Local map corpus

Set `DAWSU_CORPUS` to a flat directory of copied maps without links. Check the required Spike B filename prefixes in `the_local_corpus_matches_lazer`. The .NET tool recurses, but the Rust comparison reads only top-level `.osu` files. Replace the placeholder with that same directory.

```
dotnet run -c Release --project tools/lazer-oracle -- target/lazer-oracle-corpus "<copied-corpus-dir>"
cargo test -p dawsu-hitsounding --locked --test oracle the_local_corpus_matches_lazer -- --show-output
```

The test looks under `target/lazer-oracle-corpus/<folder-name>` in this checkout regardless of `CARGO_TARGET_DIR`. Missing configuration or results can pass as a skip. Require a positive map count and zero mismatches. Keep third-party maps and results out of Git.

## Audio priming

Run the second command alone to check committed synthetic fixtures. Use the first to refresh their snapshots.

```
dotnet run -c Release --project tools/lazer-oracle -- --audio tests/fixtures/lazer-oracle-audio tests/fixtures/audio-oracle
cargo test -p dawsu-audio --locked --test oracle
```

For copied songs, use the [local audio command](../../../tools/lazer-oracle/README.md) with output under `target/`. The [audio test](../../../crates/dawsu-audio/tests/oracle.rs) reads only committed fixture locations. Check `header.mp3_oldgaps` is `1`, compare sample rate and channels exactly, and report duration and threshold onset differences in frames and milliseconds against the test tolerance.

## Update the lazer pin

Keep the game and all ruleset packages on one release and match its target framework. For a JSON schema change, increment `ResultFormatVersion` in `Program.cs`.

```
dotnet restore tools/lazer-oracle/LazerOracle.csproj --force-evaluate
dotnet restore tools/lazer-oracle/LazerOracle.csproj --locked-mode
```

Regenerate both map and audio snapshots. Verify the new `header.lazer_version` and investigate every behavior change, especially timing, sliders, samples and lookup names. Run `cargo test -p dawsu-hitsounding -p dawsu-osu-format --locked` and the audio test. Keep the project, [lockfile](../../../tools/lazer-oracle/packages.lock.json), snapshots and matching code together. Search for the old version and SHA in active documentation and update [notices](../../../THIRD-PARTY-NOTICES.md) if ports advance.

## Mapset Verifier on Windows

Keep GPL-licensed MV in a separate loopback process. Consume JSON only and keep its source and message text out of dawsu! code. Follow the [setup notes](../../../tools/mv-oracle/README.md) for the source checkout and executable overrides. Build once per `MV_SHA`. The first restore needs NuGet access.

Before [generating cases](../../../crates/dawsu-application/tests/it/mv_cases.rs), set `MV_SONGS_DIR` to copied sets or an empty scratch directory to avoid the live Songs default. The generator clears `target/mv-oracle/cases` and its sibling `work`. If overriding `MV_CASES_DIR`, reserve both directories for this run and pass the same cases path to `run.mjs` with `--cases`.

```
node tools/mv-oracle/build.mjs
cargo test -p dawsu-application --locked --test it write_mv_oracle_cases -- --ignored --nocapture
node tools/mv-oracle/run.mjs
node --test tools/mv-oracle/oracle.test.mjs
```

Check `manifest.txt` for refused writes and `target/mv-oracle/report.json` for actual case counts. Require a positive pass count and exit 0 without `--allow-skip`. The [runner](../../../tools/mv-oracle/run.mjs) exits 2 for missing inputs or skipped cases unless a failure takes precedence. [Verdict logic](../../../tools/mv-oracle/oracle.mjs) skips unreadable originals and fails unreadable outputs or new Problem, Warning or Error issues with exit 1.

Get owner approval before adding an [allowlist entry](../../../tools/mv-oracle/expected-new-issues.json). Each entry cancels one matching occurrence per applicable case. When changing `MV_SHA`, update the setup notes, rebuild, rerun every case and review the allowlist with the pin.
