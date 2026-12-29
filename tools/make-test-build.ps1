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
     DAWSU_BUILD_COMMIT stays the checklist and profile key (<short sha> or <short sha>-dirty).
     The title also shows a local build number and time, even when two builds share that key.
  3. Checks that dawsu-native.exe holds the test-build marker (plan 3.9 item 4), then copies
     dawsu-native.exe and dawsu-helper.exe to -OutDir.
  4. Runs `dawsu-helper checklist build`, which writes checklist.json and only then appends the
     build to builds.json. A failed build, marker check or copy stops before this step.

-ChecklistOnly builds and copies only the CLI and skips the app: use it with a temp -DataDir
and -OutDir to try the list against a copy of the repo.

-TimingOnly builds just dawsu-timing.exe. Supply a new or empty -OutDir.
It shares the test build number but skips the helper and checklist.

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
    [switch]$ChecklistOnly,
    [switch]$TimingOnly
)

$ErrorActionPreference = 'Stop'

function Get-FullPath([string]$Path) {
    [System.IO.Path]::GetFullPath($Path).TrimEnd('\', '/')
}

# Seed once from the existing checklist history. It can skip identical builds and drop
# old entries, so using its length on subsequent builds would eventually repeat numbers.
function Get-NextTestBuildNumber([string]$CounterPath) {
    if (Test-Path -LiteralPath $CounterPath) {
        $last = [IO.File]::ReadAllText($CounterPath).Trim()
        if ($last -notmatch '^[1-9][0-9]*$') { throw "Invalid test build number in $CounterPath." }
        return [int]$last + 1
    }
    $history = Join-Path $DataDir 'builds.json'
    if (Test-Path -LiteralPath $history) {
        $record = Get-Content -LiteralPath $history -Raw | ConvertFrom-Json
        return $record.builds.Count + 1
    }
    return 1
}

$Repo = Get-FullPath $Repo
$DataDir = Get-FullPath $DataDir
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
$processNames = 'dawsu-native', 'dawsu-helper'
if ($TimingOnly) {
    if ($ChecklistOnly -or $extra.Count) { throw '-TimingOnly cannot be combined with -ChecklistOnly or -Features.' }
    if (-not $PSBoundParameters.ContainsKey('OutDir')) { throw '-TimingOnly requires an explicit -OutDir.' }
    $processNames = 'dawsu-timing'
}
$running = @(Get-Process -Name $processNames -ErrorAction SilentlyContinue | Where-Object {
        $_.Path -and ((Get-FullPath (Split-Path -Parent $_.Path)) -ieq $OutDir)
    })
if ($running.Count -gt 0) {
    $list = ($running | ForEach-Object { "$($_.Name) (pid $($_.Id))" }) -join ', '
    throw "Close the test build first: $list runs from $OutDir."
}
if ($TimingOnly) {
    if ([IO.File]::Exists($OutDir) -or ([IO.Directory]::Exists($OutDir) -and [IO.Directory]::GetFileSystemEntries($OutDir).Length)) {
        throw "-TimingOnly requires a new or empty output folder: $OutDir."
    }
    $manifest = [IO.File]::ReadAllText((Join-Path $Repo 'Cargo.toml'))
    if ($manifest -notmatch '(?m)^\[workspace\.package\]\s+version\s*=\s*"([^"]+)"') {
        throw 'Cannot read workspace package version.'
    }
    $version = $Matches[1]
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
$oldBuildTime = $env:DAWSU_TEST_BUILD_TIME
$oldBuildNumber = $env:DAWSU_TEST_BUILD_NUMBER
$numberLock = $null
$buildTime = [DateTimeOffset]::Now.ToString('yyyy-MM-dd HH:mm:ss zzz', [Globalization.CultureInfo]::InvariantCulture)
Push-Location -LiteralPath $Repo
try {
    $env:DAWSU_BUILD_COMMIT = $buildId
    if (-not $ChecklistOnly) {
        # All output folders in this helper profile share a sequence. Hold the lock
        # through the copy so concurrent packagers cannot publish the same number.
        [void][IO.Directory]::CreateDirectory($DataDir)
        $counterPath = Join-Path $DataDir 'build-number.txt'
        try {
            $numberLock = [IO.FileStream]::new("$counterPath.lock", [IO.FileMode]::OpenOrCreate,
                [IO.FileAccess]::Write, [IO.FileShare]::None, 4096, [IO.FileOptions]::DeleteOnClose)
        }
        catch [IO.IOException] {
            throw "Cannot reserve a test build number. If another build is running, let it finish first. $($_.Exception.Message)"
        }
        $buildNumber = Get-NextTestBuildNumber $counterPath
        $env:DAWSU_TEST_BUILD_NUMBER = "$buildNumber"
        $env:DAWSU_TEST_BUILD_TIME = $buildTime
        if ($TimingOnly) {
            Write-Host "Building dawsu! Timing TEST #$buildNumber - $version - $buildTime - $buildId"
            & $Cargo build -p dawsu-timing-app --bin dawsu-timing --profile testbuild --locked --target-dir $TargetDir
        }
        else {
            Write-Host "Building dawsu! TEST #$buildNumber - $buildTime - $buildId"
            & $Cargo build -p dawsu-native --profile testbuild --locked --features ($features -join ',') --target-dir $TargetDir
        }
        if ($LASTEXITCODE -ne 0) { throw "The app build failed (exit $LASTEXITCODE). builds.json is not changed." }
    }
    # A dependency's [[bin]] is not built by `-p dawsu-native`.
    if (-not $TimingOnly) {
        & $Cargo build -p dawsu-test-helper --profile testbuild --locked --bin dawsu-helper --target-dir $TargetDir
        if ($LASTEXITCODE -ne 0) { throw "The dawsu-helper build failed (exit $LASTEXITCODE). builds.json is not changed." }
    }

    # 2b. Only a marked test app can be copied. Release packages reject this marker.
    $release = Join-Path $TargetDir 'testbuild'
    if (-not $ChecklistOnly) {
        $appName = if ($TimingOnly) { 'dawsu-timing.exe' } else { 'dawsu-native.exe' }
        $exe = Join-Path $release $appName
        $bytes = [System.IO.File]::ReadAllBytes($exe)
        $text = [System.Text.Encoding]::GetEncoding(28591).GetString($bytes)
        if ($text.IndexOf('DAWSU_TEST_HELPER_MARKER', [System.StringComparison]::Ordinal) -lt 0) {
            throw "$exe has no test-build marker (DAWSU_TEST_HELPER_MARKER). Nothing is copied and builds.json is not changed."
        }
    }

    # 3. Reserve the number just before publishing the app. A later checklist failure
    # must never cause a number already embedded in a copied exe to be reused.
    New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
    if (-not $ChecklistOnly) {
        $temp = "$counterPath.$([Guid]::NewGuid().ToString('N')).tmp"
        [IO.File]::WriteAllText($temp, "$buildNumber")
        [IO.File]::Move($temp, $counterPath, $true)
        if ($TimingOnly) {
            $destination = Join-Path $OutDir $appName
            [IO.File]::Copy($exe, $destination, $false)
            Write-Host "dawsu! Timing TEST #$buildNumber - $version - $buildTime - $buildId is in $destination."
            return
        }
        Copy-Item -LiteralPath $exe -Destination (Join-Path $OutDir 'dawsu-native.exe') -Force
    }
    Copy-Item -LiteralPath (Join-Path $release 'dawsu-helper.exe') -Destination (Join-Path $OutDir 'dawsu-helper.exe') -Force
}
finally {
    if ($null -ne $numberLock) { $numberLock.Dispose() }
    Pop-Location
    $env:DAWSU_BUILD_COMMIT = $oldCommit
    $env:DAWSU_TEST_BUILD_TIME = $oldBuildTime
    $env:DAWSU_TEST_BUILD_NUMBER = $oldBuildNumber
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

if ($ChecklistOnly) {
    Write-Host "Checklist for $buildId is in $DataDir."
}
else {
    Write-Host "dawsu! TEST #$buildNumber - $buildTime - $buildId is in $OutDir."
}
