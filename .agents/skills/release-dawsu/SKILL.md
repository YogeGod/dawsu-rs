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
   node tools/verify-handoff.mjs
   ```
   Follow the repo's independent pre-merge review gate (`/ready-review`) before merging or tagging.
2. From the clean, verified commit, build the matching Release sidecar against Steinberg VST 3 SDK `v3.8.1_build_84` (see `.agents/skills/vst3-host-dev/SKILL.md`). Copy it to `$env:CARGO_TARGET_DIR\release\dawsu_vst3_host.exe` (default `target\release`). Record its hash and the commit.

**Done when:** `node tools/verify-handoff.mjs` (without `--auto`, so it checks everything) and `/ready-review` are green on the release commit, and `dawsu_vst3_host.exe` (built from the same commit against SDK `v3.8.1_build_84`) is copied to the release target directory with its SHA-256 and commit SHA recorded.

## 3. Windows packaging & flat-ZIP verification

1. Install Inno Setup 6. Set `$version` to the validated Cargo version, `$freshOutput` to a new empty directory and `$stagedPacks` to the reviewed external `approved-packs` copy. Keep the 165 files unchanged through compilation. Never put pack audio in Git. For beta run
   ```powershell
   pwsh -NoProfile -File tools/package-release.ps1 -Version $version -OutputDir $freshOutput -BetaHelper -RequireVst3Host -RequireApprovedPacks -ApprovedPacksDir $stagedPacks
   ```
   For stable, alpha and rc omit only `-BetaHelper`. Stop on any error. Never promote development output or reuse a previous build.
2. Confirm `$freshOutput` contains exactly these three files
   - `dawsu-v<semver>-windows-x64-portable.zip`
   - `dawsu-v<semver>-windows-x64-setup.exe` (requires Inno Setup 6 `ISCC.exe` on `PATH` or default install path)
   - `SHA256SUMS.txt` (lowercase SHA-256 + two spaces + filename for every `.zip` and `.exe`)
3. Verify the **flat-ZIP updater contract** (`crates/dawsu-updater` rejects archives containing subdirectories and requires `portable.marker`):
   - Inspect entries inside `dawsu-v<semver>-windows-x64-portable.zip` (e.g., via `[System.IO.Compression.ZipFile]::OpenRead(...)`) and confirm zero `/` or `\` directory entries and presence of `dawsu.exe`, `dawsu_vst3_host.exe`, `portable.marker`, `LICENSE`, `PRIVACY.md`, `README.md`, and `THIRD-PARTY-NOTICES.md`.
   - Confirm every digest in `$freshOutput/SHA256SUMS.txt` matches `Get-FileHash -Algorithm SHA256` on the corresponding artifact.

**Done when:** All three artifacts exist in `$freshOutput`, the portable ZIP is strictly flat with `dawsu.exe`, `dawsu_vst3_host.exe`, `portable.marker`, and the four legal docs, and every `SHA256SUMS.txt` hash matches.

## 4. Tagging & GitHub Releases (`.github/workflows/release.yml`)

1. Hand the owner copy-paste commands to push `main` and an annotated tag `v<semver>` matching `Cargo.toml` verbatim (agents stay local and hand push commands to the owner):
   ```powershell
   git push origin main
   git tag -a v<semver> -m "Release v<semver>"
   git push origin v<semver>
   ```
2. Tags and manual dispatch (version required) only validate the Windows portable package. CI never builds Setup, receives audio, uploads artifacts or publishes. Require successful checks and verify the tag resolves to the tested commit.
3. Before publication, install the tested Setup on a fresh machine with all three tasks selected. Compare all 13 eligible drum maps and their credits against the repo, both audio groups and credits against the pinned manifest, and verify Media and Drum discovery. Complete the candidate release checks including rollback.
4. Only with separate publication approval, stage exactly the tested Setup, portable ZIP and matching SHA256SUMS.txt in a draft. Download and compare all three hashes before publishing. Mark alpha as prerelease and beta, rc and stable as official Latest. Recheck public downloads and updater behavior after publication.

**Done when:** CI portable validation passed on the pushed tag resolving to the tested commit, fresh-machine Setup + pack + rollback checks passed, and (only after separate publication approval) the published GitHub Release assets match the recorded SHA-256 hashes and pass live download and updater checks.

## 5. Release gotchas

- **Push-guard & PR/tag handoff:** Use `t3-code` MCP `pull_request_*` tools for PR branch pushes/merges; hand tag creation/push (`git tag` / `git push origin v<semver>`) to the owner in their terminal.
- **PowerShell script encoding:** Keep `.ps1` files pure ASCII or UTF-8 with BOM so Windows PowerShell 5.1 parses them cleanly; `bump-version.ps1` writes UTF-8 no-BOM with LF line endings for repo text files.
- **Tight Drive C space:** `dawsu-updater` SHA-256 tests write temporary files to `%TEMP%`; set `$env:TEMP` and `$env:TMP` to a drive with free space if Drive C is nearly full.
- **Tag-vs-manifest mismatch:** `package-release.ps1 -Version` throws immediately if the tag/input version differs from `Cargo.toml`, so always bump and commit `Cargo.toml` before tagging.
