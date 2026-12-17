---
name: release-dawsu
description: Bumping dawsu! SemVer and Windows PE versions, updating CHANGELOG.md, packaging Windows setup installers and flat portable ZIPs with tools/package-release.ps1 -RequireVst3Host, verifying SHA256SUMS.txt and flat-ZIP updater constraints, and tagging/checking GitHub Releases.
---

# Release & Packaging Workflow (`dawsu!`)

Authoritative scripts and workflow: `tools/bump-version.ps1`, `tools/semver-pe.ps1`, `tools/package-release.ps1`, `installer/dawsu.iss`, `CHANGELOG.md`, and `.github/workflows/release.yml`.

## 1. Version bump & `CHANGELOG.md`

1. Always dry-run the version bump first to verify every manifest and doc pattern matches before modifying files:
   ```powershell
   pwsh -NoProfile -File tools/bump-version.ps1 -Version <semver> -DryRun
   ```
2. Apply the bump (accepts `<semver>` with or without a leading `v`, e.g. `1.8.0-alpha.3` or `1.8.0`):
   ```powershell
   pwsh -NoProfile -File tools/bump-version.ps1 <semver>
   ```
   This atomically updates (with LF line endings) `Cargo.toml`, `Cargo.lock`, `installer/dawsu.iss`, `docs/PRODUCT.md`, `docs/wiki/Reporting-Bugs.md`, and `.github/ISSUE_TEMPLATE/bug_report.yml`, and verifies `apps/native/Cargo.toml` inherits `version.workspace = true`.
   - `tools/semver-pe.ps1` derives a strictly monotonic 4-part Windows PE numeric version (`Major.Minor.Patch.Build`): `alpha.N -> N`, `beta.N -> 10000+N`, `rc.N -> 20000+N`, stable `-> 30000` (prerelease number must stay in `0..9999`).
3. Roll `CHANGELOG.md`: move entries under `## Unreleased` into a new `## <semver> (<YYYY-MM-DD>)` heading and reset `## Unreleased` to `Nothing yet.`.
4. Verify updater version-parsing tests:
   ```powershell
   cargo test -p dawsu-updater --locked
   ```

**Done when:** `git diff --stat` shows only the expected version-bearing files plus `CHANGELOG.md` (with LF endings intact) and `cargo test -p dawsu-updater --locked` passes.

## 2. Pre-release gate & VST3 sidecar check

1. Run the full workspace verification gate on the release commit:
   ```powershell
   node tools/verify-handoff.mjs --auto
   ```
   Follow the repo's independent pre-merge review gate (`/ready-review`) before merging or tagging.
2. Confirm `dawsu_vst3_host.exe` is built against pinned Steinberg VST 3 SDK **`v3.8.1_build_84`** (see `.agents/skills/vst3-host-dev/SKILL.md`) and located in one of the paths `tools/package-release.ps1` searches:
   - `$env:CARGO_TARGET_DIR\release\dawsu_vst3_host.exe` (or `target\release\dawsu_vst3_host.exe`)
   - `native\vst3-host\build\Release\dawsu_vst3_host.exe`

**Done when:** `node tools/verify-handoff.mjs --auto` exits `0` and `dawsu_vst3_host.exe` is present.

## 3. Windows packaging & flat-ZIP verification

1. Build and package all Windows x64 release artifacts with `-RequireVst3Host` (honors `$env:CARGO_TARGET_DIR`; add `-SkipBuild` if `cargo build --release -p dawsu-native --locked` already succeeded):
   ```powershell
   pwsh -NoProfile -File tools/package-release.ps1 -RequireVst3Host
   ```
   Passing `-RequireVst3Host` fails fast if `dawsu_vst3_host.exe` is missing instead of silently shipping a build without VST3 support.
2. Confirm `dist/release/` contains all three expected artifacts:
   - `dawsu-v<semver>-windows-x64-portable.zip`
   - `dawsu-v<semver>-windows-x64-setup.exe` (requires Inno Setup 6 `ISCC.exe` on `PATH` or default install path)
   - `SHA256SUMS.txt` (lowercase SHA-256 + two spaces + filename for every `.zip` and `.exe`)
3. Verify the **flat-ZIP updater contract** (`crates/dawsu-updater` rejects archives containing subdirectories and requires `portable.marker`):
   - Inspect entries inside `dawsu-v<semver>-windows-x64-portable.zip` (e.g., via `[System.IO.Compression.ZipFile]::OpenRead(...)`) and confirm zero `/` or `\` directory entries and presence of `dawsu.exe`, `dawsu_vst3_host.exe`, `portable.marker`, `LICENSE`, `PRIVACY.md`, `README.md`, and `THIRD-PARTY-NOTICES.md`.
   - Confirm every digest in `dist/release/SHA256SUMS.txt` matches `Get-FileHash -Algorithm SHA256` on the corresponding artifact.

**Done when:** All three artifacts exist in `dist/release/`, the portable ZIP is strictly flat with `dawsu.exe`, `dawsu_vst3_host.exe`, `portable.marker`, and the four legal docs, and every `SHA256SUMS.txt` hash matches.

## 4. Tagging & GitHub Releases (`.github/workflows/release.yml`)

1. Hand the owner copy-paste commands to push `main` and an annotated tag `v<semver>` matching `Cargo.toml` verbatim (agents stay local and hand push commands to the owner):
   ```powershell
   git push origin main
   git tag -a v<semver> -m "Release v<semver>"
   git push origin v<semver>
   ```
2. Pushing `v*` triggers `.github/workflows/release.yml` (authoritative source for the 4 platform jobs: Windows x64, macOS arm64, macOS x64, Linux x64, plus combined `SHA256SUMS.txt` and `Publish GitHub Release`).
   - `prerelease: true` only for `-alpha` tags; `-beta`, `-rc`, and stable tags publish as full official `Latest` releases.
   - For dry-run CI packaging without publishing a release, trigger `workflow_dispatch` with the optional `version` input.
3. Verify the published run and release:
   ```powershell
   gh run list --workflow=release.yml --limit 3
   gh release view v<semver>
   ```

**Done when:** Tag `v<semver>` matches `Cargo.toml`, the `Release` workflow jobs are green, and GitHub Releases shows all platform assets, combined `SHA256SUMS.txt`, and the right prerelease flag.

## 5. Release gotchas

- **Audio sample packs (`-ApprovedPacksDir`):** Default CI and local builds ship Drum Maps + `CREDITS.md` only (no pack audio) unless cleared audio packs are supplied via `installer/approved-packs/` or `-ApprovedPacksDir`.
- **Push-guard & PR/tag handoff:** Use `t3-code` MCP `pull_request_*` tools for PR branch pushes/merges; hand tag creation/push (`git tag` / `git push origin v<semver>`) to the owner in their terminal.
- **PowerShell script encoding:** Keep `.ps1` files pure ASCII or UTF-8 with BOM so Windows PowerShell 5.1 parses them cleanly; `bump-version.ps1` writes UTF-8 no-BOM with LF line endings for repo text files.
- **Tight Drive C space:** `dawsu-updater` SHA-256 tests write temporary files to `%TEMP%`; set `$env:TEMP` and `$env:TMP` to a drive with free space if Drive C is nearly full.
- **Tag-vs-manifest mismatch:** `package-release.ps1 -Version` throws immediately if the tag/input version differs from `Cargo.toml`, so always bump and commit `Cargo.toml` before tagging.
