<#
.SYNOPSIS
    Builds and packages dawsu! for Windows x64 GitHub Releases.

.DESCRIPTION
    1. Optionally builds `dawsu-native.exe` (via `cargo build --locked`). Refuses an exe that is a
       GUI Test Helper test build (it holds DAWSU_TEST_HELPER_MARKER), also with -SkipBuild.
    2. Stages `dawsu-native.exe` as `dawsu.exe`, `dawsu_vst3_host.exe` (if built), and docs into a flat folder.
    3. Produces `dawsu-v<version>-windows-x64-portable.zip`.
    4. Invokes Inno Setup (`ISCC.exe`) if installed to produce `dawsu-v<version>-windows-x64-setup.exe`.
    5. Writes `SHA256SUMS.txt` covering every release artifact in the output directory.

.PARAMETER ApprovedPacksDir
    Optional installer-only input. Supply a reviewed directory containing Hitsounds and/or
    Drums, each with a CREDITS.md and only audio cleared for distribution. Never point this
    at an unreviewed sample library. The portable ZIP and updater stay flat.

.EXAMPLE
    pwsh tools/package-release.ps1
    pwsh tools/package-release.ps1 -SkipBuild -Profile debug
    pwsh tools/package-release.ps1 -ApprovedPacksDir C:\stage\approved-packs
#>
[CmdletBinding()]
param(
    [string]$Version = "",
    [ValidateSet("release", "debug")]
    [string]$Profile = "release",
    [string]$OutputDir = "",
    [switch]$BetaHelper,
    [switch]$SkipBuild,
    [switch]$SkipInstaller,
    [switch]$RequireVst3Host,
    [string]$ApprovedPacksDir = ""
)

if ($BetaHelper -and $SkipBuild) { throw "-BetaHelper cannot be combined with -SkipBuild." }
Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

. (Join-Path $PSScriptRoot "semver-pe.ps1")

# The portable zip must stay flat: updater.rs rejects archives with subdirectories.
function Assert-FlatStageDir {
    param([Parameter(Mandatory)][string]$StageDir)
    if (-not (Test-Path -LiteralPath $StageDir -PathType Container)) {
        throw "Stage folder does not exist or is not a directory: $StageDir"
    }
    $dirs = @(Get-ChildItem -LiteralPath $StageDir -Directory -Force -ErrorAction Stop)
    if ($dirs.Count -gt 0) {
        throw "Stage folder $StageDir must be flat but contains subfolder(s): $(($dirs | ForEach-Object { $_.Name }) -join ', ')"
    }
}

# True when the file holds the GUI Test Helper's test-build marker bytes. Latin-1 maps each byte
# to one char, so an ordinal search finds the ASCII marker anywhere in a binary (PowerShell 5.1 too).
function Test-TestBuildMarker {
    param([Parameter(Mandatory)][string]$Path)
    $bytes = [System.IO.File]::ReadAllBytes($Path)
    $text = [System.Text.Encoding]::GetEncoding(28591).GetString($bytes)
    return $text.IndexOf("DAWSU_TEST_HELPER_MARKER", [System.StringComparison]::Ordinal) -ge 0
}

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$RootCargoTomlPath = Join-Path $RepoRoot "Cargo.toml"
$CargoTomlPath = Join-Path $RepoRoot "apps\native\Cargo.toml"

$toml = [System.IO.File]::ReadAllText($CargoTomlPath)
if ($toml -match '(?m)^version\s*=\s*"([^"]+)"') {
    $CargoVersion = $Matches[1]
} elseif ($toml -match '(?m)^version\.workspace\s*=\s*true\b') {
    $rootToml = [System.IO.File]::ReadAllText($RootCargoTomlPath)
    if ($rootToml -match '(?ms)^\[workspace\.package\]\r?\n(?:[^\[]*?\r?\n)?version\s*=\s*"([^"]+)"') {
        $CargoVersion = $Matches[1]
    } else {
        throw "Could not read [workspace.package] version from $RootCargoTomlPath"
    }
} else {
    throw "Could not read version from $CargoTomlPath"
}
if ($Version -and ($Version -creplace "^[vV]", "") -cne $CargoVersion) {
    throw "Version mismatch: -Version $Version but Cargo.toml has $CargoVersion."
}
$Version = $CargoVersion
if ($BetaHelper -and $Version -cnotmatch '\A[0-9]+\.[0-9]+\.[0-9]+-beta\.(0|[1-9][0-9]*)(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?\z') {
    throw "-BetaHelper requires a beta version."
}

if (-not $OutputDir) {
    $OutputDir = Join-Path $RepoRoot "dist\release"
}
$StageDir = Join-Path $RepoRoot "dist\stage\windows-x64"

# Only enable a checkbox for a populated, explicitly supplied pack group.
$packDefines = @()
if ($ApprovedPacksDir) {
    if ($SkipInstaller) { throw "Approved packs require an installer." }
    $root = Get-Item -LiteralPath $ApprovedPacksDir -Force
    if (-not $root.PSIsContainer -or $root.Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw "Expected a local directory for approved packs."
    }
    foreach ($group in Get-ChildItem -LiteralPath $root.FullName -Force) {
        if (-not $group.PSIsContainer -or $group.Name -cnotin @("Hitsounds", "Drums") -or
            $group.Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw "Unexpected pack group: $($group.Name)"
        }
        $credits = Join-Path $group.FullName "CREDITS.md"
        $audio = 0
        foreach ($item in Get-ChildItem -LiteralPath $group.FullName -Force -Recurse) {
            if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint -or
                $item.Name -match 'GGD|Get[ _-]*Good|Garstka|Gartska|One Kit Wonder') {
                throw "Excluded pack entry: $($item.FullName)"
            }
            if ($item.PSIsContainer -or $item.FullName -eq $credits) { continue }
            if ($item.Extension -notin @(".wav", ".ogg", ".mp3", ".flac") -or $item.Length -eq 0) {
                throw "Unexpected pack file: $($item.FullName)"
            }
            $audio++
        }
        if (-not $audio -or -not (Test-Path -LiteralPath $credits -PathType Leaf) -or
            [string]::IsNullOrWhiteSpace([IO.File]::ReadAllText($credits))) {
            throw "$($group.Name) requires audio and CREDITS.md."
        }
        $packDefines += "/D$($group.Name)Dir=$($group.FullName)"
    }
    if (-not $packDefines) { throw "No approved pack groups found." }
}

Write-Host "==> Packaging dawsu! v$Version ($Profile, native)"

if (-not $SkipBuild) {
    Write-Host "==> Building dawsu-native ($Profile)..."
    $cargoArgs = @("build", "-p", "dawsu-native", "--locked")
    if ($Profile -eq "release") {
        $cargoArgs += "--release"
    }
    if ($BetaHelper) { $cargoArgs += @("--features", "beta-helper") }
    Push-Location $RepoRoot
    try {
        $client = $env:DAWSU_GITHUB_CLIENT_ID
        $relay = $env:DAWSU_REPORT_RELAY
        $env:DAWSU_GITHUB_CLIENT_ID = $null
        $env:DAWSU_REPORT_RELAY = $null
        & cargo @cargoArgs
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }
    } finally {
        $env:DAWSU_GITHUB_CLIENT_ID = $client
        $env:DAWSU_REPORT_RELAY = $relay
        Pop-Location
    }
}

$TargetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $RepoRoot "target" }
$AppExe = Join-Path $TargetDir "$Profile\dawsu-native.exe"
if (-not (Test-Path $AppExe)) {
    throw "Expected binary not found at $AppExe (run without -SkipBuild first)."
}
# A GUI Test Helper test build carries DAWSU_TEST_HELPER_MARKER. Never package one, also with
# -SkipBuild. Checked before anything is staged.
if (Test-TestBuildMarker $AppExe) {
    throw "Refusing to package ${AppExe}: it is a test build (DAWSU_TEST_HELPER_MARKER found). Build the release without extra features."
}

# Locate optional VST3 sidecar host next to target binary or in native/vst3-host build dirs.
$Vst3HostCandidates = @(
    (Join-Path $TargetDir "$Profile\dawsu_vst3_host.exe"),
    (Join-Path $RepoRoot "target\$Profile\dawsu_vst3_host.exe"),
    (Join-Path $RepoRoot "native\vst3-host\build\Release\dawsu_vst3_host.exe"),
    (Join-Path $RepoRoot "native\vst3-host\build\dawsu_vst3_host.exe")
) | Select-Object -Unique
$Vst3HostExe = $Vst3HostCandidates | Where-Object { Test-Path $_ } | Select-Object -First 1

# Prepare clean staging directory
if (Test-Path $StageDir) {
    Remove-Item -Recurse -Force $StageDir
}
New-Item -ItemType Directory -Force -Path $StageDir | Out-Null
New-Item -ItemType Directory -Force -Path $OutputDir | Out-Null

Copy-Item $AppExe (Join-Path $StageDir "dawsu.exe")
if ($Vst3HostExe) {
    Write-Host "==> Bundling VST3 sidecar: $Vst3HostExe"
    Copy-Item $Vst3HostExe (Join-Path $StageDir "dawsu_vst3_host.exe")
} elseif ($RequireVst3Host) {
    throw "dawsu_vst3_host.exe not found (checked: $($Vst3HostCandidates -join ', ')) and -RequireVst3Host was set."
} else {
    Write-Warning "dawsu_vst3_host.exe not found; packaging without VST3 sidecar."
}

foreach ($doc in @("LICENSE", "README.md", "PRIVACY.md", "THIRD-PARTY-NOTICES.md")) {
    $docPath = Join-Path $RepoRoot $doc
    Copy-Item -LiteralPath $docPath -Destination (Join-Path $StageDir $doc)
}

Assert-FlatStageDir $StageDir

# Build flat portable ZIP (updater.rs enforces flat archives with no subdirectories and checks portable.marker)
$PortableStageDir = Join-Path $OutputDir "portable-stage"
if (Test-Path $PortableStageDir) { Remove-Item -Recurse -Force $PortableStageDir }
New-Item -ItemType Directory -Force -Path $PortableStageDir | Out-Null
Get-ChildItem -Path $StageDir -File | Copy-Item -Destination $PortableStageDir
[System.IO.File]::WriteAllText((Join-Path $PortableStageDir "portable.marker"), "portable`n")

$PortableName = "dawsu-v$Version-windows-x64-portable.zip"
$PortableZip = Join-Path $OutputDir $PortableName
if (Test-Path $PortableZip) {
    Remove-Item -Force $PortableZip
}
Write-Host "==> Creating portable archive: $PortableZip"
Compress-Archive -Path (Join-Path $PortableStageDir "*") -DestinationPath $PortableZip -CompressionLevel Optimal
Remove-Item -Recurse -Force $PortableStageDir

# Optional Inno Setup installer
if (-not $SkipInstaller) {
    $IsccCandidates = @(
        (Get-Command "ISCC.exe" -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source -ErrorAction SilentlyContinue),
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
        "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
    ) | Where-Object { $_ -and (Test-Path $_) }
    $Iscc = $IsccCandidates | Select-Object -First 1

    if ($Iscc) {
        $IssPath = Join-Path $RepoRoot "installer\dawsu.iss"
        $NumericVersion = ConvertTo-WindowsNumericVersion $Version
        Write-Host "==> Building Inno Setup installer via $Iscc (numeric version $NumericVersion)"
        & $Iscc "/DMyAppVersion=$Version" "/DMyAppNumericVersion=$NumericVersion" "/DSourceDir=$StageDir" "/DOutputDir=$OutputDir" @packDefines $IssPath
        if ($LASTEXITCODE -ne 0) { throw "ISCC.exe failed with exit code $LASTEXITCODE" }
    } elseif ($ApprovedPacksDir) {
        throw "Approved packs require Inno Setup (ISCC.exe)."
    } else {
        Write-Host "==> Inno Setup (ISCC.exe) not found; skipping installer build."
    }
}

# Generate SHA256SUMS.txt for all release artifacts in OutputDir
$Artifacts = Get-ChildItem -Path $OutputDir -File |
    Where-Object { $_.Extension -in @(".zip", ".exe") } |
    Sort-Object Name

$SumLines = foreach ($artifact in $Artifacts) {
    $hash = (Get-FileHash -Algorithm SHA256 -Path $artifact.FullName).Hash.ToLowerInvariant()
    "$hash  $($artifact.Name)"
}

$SumsPath = Join-Path $OutputDir "SHA256SUMS.txt"
$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)
[System.IO.File]::WriteAllText($SumsPath, (($SumLines -join "`n") + "`n"), $Utf8NoBom)

Write-Host "==> Release artifacts ready in $OutputDir"
Get-Content $SumsPath | ForEach-Object { Write-Host "    $_" }
