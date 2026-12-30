---
name: release-dawsu
description: Bump the dawsu! version, prepare Windows and Linux packages, and verify release assets.
---

# Prepare a dawsu! release

Run from the checkout root. Follow [AGENTS.md](../../../AGENTS.md) for review and verification. Keep tagging and publication separate from local packaging.

## Set the version

Set `$version` to the approved SemVer without a leading `v`. Check the [Windows version mapping](../../../tools/semver-pe.ps1) for the fourth component. For `N` from 0 to 9999, alpha uses `N`, beta uses `10000 + N` and rc uses `20000 + N`. Stable uses 30000.

```powershell
pwsh -NoProfile -File tools/bump-version.ps1 -Version $version -DryRun
```

Review every match before applying the [bump](../../../tools/bump-version.ps1). The dry run skips the lockfile. The real run writes one file at a time and tries an offline workspace update before retrying online.

```powershell
pwsh -NoProfile -File tools/bump-version.ps1 -Version $version
```

Check [Cargo.toml](../../../Cargo.toml), [GUI version inheritance](../../../apps/gui/Cargo.toml), Cargo.lock, [Setup](../../../installer/dawsu.iss), [Product](../../../docs/PRODUCT.md), [Reporting Bugs](../../../docs/wiki/Reporting-Bugs.md) and the [bug report template](../../../.github/ISSUE_TEMPLATE/bug_report.yml). Investigate unrelated dependency changes. Move Unreleased entries in the [changelog](../../../CHANGELOG.md) under `## <semver> (<YYYY-MM-DD>)` and reset Unreleased to `Nothing yet.` Run `cargo test -p dawsu-updater --locked` for the [updater tests](../../../crates/dawsu-updater/src/tests.rs).

## Build the Windows candidate

Build the [Release sidecar](../vst3-host-dev/SKILL.md) from the clean release commit that passed [full verification](../verify-dawsu/SKILL.md). Record the commit and host SHA-256. Copy the matching executable into the active Cargo target's `release` directory (`CARGO_TARGET_DIR` or the checkout's `target`) and verify the copy.

[Windows packaging](../../../tools/package-release.ps1) with `-RequireApprovedPacks` accepts **only** that copy. Other runs search the active target profile, the checkout's `target/<profile>`, `native/vst3-host/build/Release` and then `native/vst3-host/build` in order. Check the path printed during bundling.

Use Inno Setup 6, a new empty `$freshOutput` and a reviewed external `$stagedPacks` directory. Keep the packs unchanged through compilation and out of Git. The [pack checks](../../../tools/approved-packs.ps1) validate the [pinned manifest](../../../installer/approved-packs.sha256) and its files. The script recreates `dist/stage/windows-x64` even with a custom output directory.

For beta, ensure `DAWSU_BUILD_COMMIT` is unset or matches the release commit and run the following command. For alpha, rc and stable omit only `-BetaHelper`. Always build fresh.

```powershell
pwsh -NoProfile -File tools/package-release.ps1 -Version $version -OutputDir $freshOutput -RequireApprovedPacks -ApprovedPacksDir $stagedPacks -RequireVst3Host -BetaHelper
```

Stop on errors. Require exactly three outputs.

- `dawsu-v<semver>-windows-x64-setup.exe`
- `dawsu-v<semver>-windows-x64-portable.zip`
- `SHA256SUMS.txt` with one lowercase SHA-256, two spaces and the filename per binary artifact

Recompute both digests with `Get-FileHash -Algorithm SHA256`. Check the [updater's flat ZIP rules](../../../crates/dawsu-updater/src/install.rs). Require only top-level `dawsu.exe`, `dawsu_vst3_host.exe`, `portable.marker`, `LICENSE`, `README.md`, `PRIVACY.md` and `THIRD-PARTY-NOTICES.md`. Compare the archived host hash with the recorded build.

## Tag and verify CI

For an authorized tag, prepare these commands for the owner with the verified commit SHA as `$releaseCommit`. Confirm the release branch points there and the tag is unused.

```powershell
git tag -a "v$version" $releaseCommit -m "Release v$version"
if ($LASTEXITCODE) { throw "Release tag creation failed" }
git push origin "refs/tags/v$version"
if ($LASTEXITCODE) { throw "Release tag push failed" }
```

Confirm the remote tag resolves to the tested commit. Check the [release workflow](../../../.github/workflows/release.yml) on that tag. A manual run also needs the matching version and commit. The workflow publishes nothing.

- Windows validates the portable ZIP with the host and skips Setup, external packs and artifact upload.
- Linux [packages](../../../tools/package-linux.sh) x64 on Ubuntu 22.04 and 24.04, adds PipeWire on 24.04, installs and starts each under Xvfb, and uploads each tarball and startup screenshot as run artifacts. Both platforms enable the beta helper for beta versions.

## Publish only with separate approval

On a fresh machine install the tested Setup with all three sample tasks selected. Compare the [drum maps and credits](../../../crates/dawsu-sound-sets/hitsound-packs/) selected by the installer with the checkout and both audio groups and credits with the manifest. Verify Media and Drum discovery and complete the candidate checks including rollback.

For Linux, select the approved variants from `dawsu-linux-x64` and `dawsu-linux-x64-pipewire` in that run. Inspect each startup screenshot and try opening, editing and saving a copied map with the packaged app. Keep the exact tested tarballs. The screenshots and CI artifact wrappers stay out of the release.

In a fresh staging folder, assemble the approved packages and one `SHA256SUMS.txt` covering each package, sorted by filename in the Windows checksum format. Record the final checksum file's own digest separately. After publication approval, compare every draft download against the staged files before publishing. Mark alpha as a prerelease and beta, rc and stable as official Latest. Recheck public download hashes and live updater behavior.
