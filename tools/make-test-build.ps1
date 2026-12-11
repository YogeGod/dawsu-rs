<#
.SYNOPSIS
Makes a dawsu! test build with the GUI Test Helper and its "What to test" list.

.DESCRIPTION
Plan 2026-12-11-gui-test-helper, section 3.6. In this order:
  1. Refuses the `inspection` feature (Claude never clicks in the app), refuses a target folder
     inside <repo>\target, and stops when a dawsu-native.exe or dawsu-helper.exe from -OutDir
     still runs (the copy would fail).
  2. Builds dawsu-native (profile testbuild, --features test-helper) and the dawsu-helper CLI into
     -TargetDir, never <repo>\target\release, so a package script can never pick up a test exe.
     DAWSU_BUILD_COMMIT is the build id the app shows: <short sha>, or <short sha>-dirty.
  3. Checks that dawsu-native.exe holds the test-build marker (plan 3.9 item 4), then copies
     dawsu-native.exe and dawsu-helper.exe to -OutDir.
  4. Runs `dawsu-helper checklist build`, which writes checklist.json and only then appends the
     build to builds.json. A failed build, marker check or copy stops before this step.

-ChecklistOnly builds and copies only the CLI and skips the app: use it with a temp -DataDir
and -OutDir to try the list against a copy of the repo.

.EXAMPLE
pwsh tools/make-test-build.ps1
#>
[CmdletBinding()]
param(
    [string]$Repo = (Split-Path -Parent $PSScriptRoot),
    [string]$RunsDir = $(if ($env:DAWSU_RUNS_DIR) { $env:DAWSU_RUNS_DIR } else { 'E:\Obsidian\Workspace\dawsu-rewrite\agents\runs' }),
    [string]$DataDir = (Join-Path $env:LOCALAPPDATA 'dawsu-rs\test-helper'),
    [string]$OutDir = $(if ($env:DAWSU_DEV_CACHE) { Join-Path $env:DAWSU_DEV_CACHE 'dawsu-test-build' } else { 'E:\dev-caches\dawsu-test-build' }),
    [string]$TargetDir = $(if ($env:DAWSU_DEV_CACHE) { Join-Path $env:DAWSU_DEV_CACHE 'cargo-target-test-helper' } else { 'E:\dev-caches\cargo-target-test-helper' }),
    [string[]]$Features = @(),
    [string]$Cargo = 'cargo',
    [switch]$ChecklistOnly
)

$ErrorActionPreference = 'Stop'

function Get-FullPath([string]$Path) {
    [System.IO.Path]::GetFullPath($Path).TrimEnd('\', '/')
}

$Repo = Get-FullPath $Repo
$OutDir = Get-FullPath $OutDir
$TargetDir = Get-FullPath $TargetDir

# 1. Refusals, before anything is built.
$extra = @($Features | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
if ($extra | Where-Object { $_ -match 'inspection' }) {
    throw 'A test build never has the inspection feature: it would let a program click in the app (plan 3.3).'
}
$repoTarget = Get-FullPath (Join-Path $Repo 'target')
if ($TargetDir -ieq $repoTarget -or $TargetDir.StartsWith($repoTarget + [System.IO.Path]::DirectorySeparatorChar, [System.StringComparison]::OrdinalIgnoreCase)) {
    throw "The target folder must be outside $repoTarget, so a release package can never take a test exe."
}
$running = @(Get-Process -Name 'dawsu-native', 'dawsu-helper' -ErrorAction SilentlyContinue | Where-Object {
        $_.Path -and ((Get-FullPath (Split-Path -Parent $_.Path)) -ieq $OutDir)
    })
if ($running.Count -gt 0) {
    $list = ($running | ForEach-Object { "$($_.Name) (pid $($_.Id))" }) -join ', '
    throw "Close the test build first: $list runs from $OutDir."
}

# The build id: <short sha>, or <short sha>-dirty (the same rule as the checklist builder).
$short = (& git -C $Repo rev-parse --short HEAD)
if ($LASTEXITCODE -ne 0) { throw "git rev-parse failed in $Repo." }
$status = @(& git -C $Repo status --porcelain)
if ($LASTEXITCODE -ne 0) { throw "git status failed in $Repo." }
$buildId = if (($status -join '').Trim()) { "$($short.Trim())-dirty" } else { $short.Trim() }

# 2. Build.
$features = @('test-helper') + $extra
$oldCommit = $env:DAWSU_BUILD_COMMIT
$env:DAWSU_BUILD_COMMIT = $buildId
Push-Location -LiteralPath $Repo
try {
    if (-not $ChecklistOnly) {
        & $Cargo build -p dawsu-native --profile testbuild --locked --features ($features -join ',') --target-dir $TargetDir
        if ($LASTEXITCODE -ne 0) { throw "The app build failed (exit $LASTEXITCODE). builds.json is not changed." }
    }
    # A dependency's [[bin]] is not built by `-p dawsu-native`.
    & $Cargo build -p dawsu-test-helper --profile testbuild --locked --bin dawsu-helper --target-dir $TargetDir
    if ($LASTEXITCODE -ne 0) { throw "The dawsu-helper build failed (exit $LASTEXITCODE). builds.json is not changed." }
}
finally {
    Pop-Location
    $env:DAWSU_BUILD_COMMIT = $oldCommit
}

# [profile.testbuild] in Cargo.toml: no LTO, 16 codegen units, incremental. Release packages
# use target\release; a test build never writes there.
$release = Join-Path $TargetDir 'testbuild'

# 2b. The test exe must carry the marker that every release package script refuses (plan 3.9
# item 4, crates/dawsu-test-helper/src/marker.rs). Without it a test exe could pass as a release.
if (-not $ChecklistOnly) {
    $exe = Join-Path $release 'dawsu-native.exe'
    $bytes = [System.IO.File]::ReadAllBytes($exe)
    $text = [System.Text.Encoding]::GetEncoding(28591).GetString($bytes)
    if ($text.IndexOf('DAWSU_TEST_HELPER_MARKER', [System.StringComparison]::Ordinal) -lt 0) {
        throw "$exe has no test-build marker (DAWSU_TEST_HELPER_MARKER). Nothing is copied and builds.json is not changed."
    }
}

# 3. Copy.
$names = if ($ChecklistOnly) { @('dawsu-helper.exe') } else { @('dawsu-native.exe', 'dawsu-helper.exe') }
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
foreach ($name in $names) {
    Copy-Item -LiteralPath (Join-Path $release $name) -Destination (Join-Path $OutDir $name) -Force
}

# 4. The list, then builds.json (both written by dawsu-helper, only after the build and the copy).
$helperArgs = @('--data-dir', $DataDir, 'checklist', 'build', '--repo', $Repo, '--build', $buildId)
if (Test-Path -LiteralPath $RunsDir -PathType Container) {
    $helperArgs += @('--runs', $RunsDir)
}
else {
    Write-Warning "No run-log folder at ${RunsDir}: the list has no run-log steps."
}
& (Join-Path $OutDir 'dawsu-helper.exe') @helperArgs
if ($LASTEXITCODE -ne 0) { throw "dawsu-helper checklist build failed (exit $LASTEXITCODE)." }

Write-Host "Test build $buildId is in $OutDir."
