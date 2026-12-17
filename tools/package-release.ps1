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
    Installer-only input matching installer/approved-packs.sha256 exactly.
.PARAMETER RequireApprovedPacks
    Enforce the local release procedure, including fresh output and both artifacts.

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
    [switch]$RequireApprovedPacks,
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

if ($RequireApprovedPacks) {
    if (!$ApprovedPacksDir -or !$RequireVst3Host -or $SkipInstaller -or $SkipBuild -or $Profile -ne "release" -or
        !$PSBoundParameters["Version"] -or !$OutputDir) {
        throw "Release Setup requires explicit version, output, approved packs, VST3 host and a fresh release build."
    }
    if ([bool]$BetaHelper -ne ($Version -cmatch '^[0-9]+\.[0-9]+\.[0-9]+-beta\.')) {
        throw "Release Setup requires -BetaHelper exactly for beta versions."
    }
    $OutputDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDir)
    if ((Test-Path -LiteralPath $OutputDir) -and
        (!(Test-Path -LiteralPath $OutputDir -PathType Container) -or
        @(Get-ChildItem -LiteralPath $OutputDir -Force).Count)) {
        throw "Release Setup requires an empty output directory."
    }
}
if (-not $OutputDir) {
    $OutputDir = Join-Path $RepoRoot "dist\release"
}
$StageDir = Join-Path $RepoRoot "dist\stage\windows-x64"

$packDefines = @()
if ($ApprovedPacksDir) {
    if ($SkipInstaller) { throw "Approved packs require an installer." }
    . (Join-Path $PSScriptRoot "approved-packs.ps1")
    $packDefines = @(Get-ApprovedPackDefines $ApprovedPacksDir)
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
        $oldCommit = $env:DAWSU_BUILD_COMMIT
        $env:DAWSU_GITHUB_CLIENT_ID = $null
        $env:DAWSU_REPORT_RELAY = $null
        if ($BetaHelper -and -not $env:DAWSU_BUILD_COMMIT -and (Test-Path (Join-Path $RepoRoot ".git"))) {
            $prevEap = $ErrorActionPreference
            $ErrorActionPreference = "Continue"
            try {
                $sha = (& git rev-parse --short HEAD 2>$null | Out-String).Trim()
                if ($LASTEXITCODE -eq 0 -and $sha) {
                    $env:DAWSU_BUILD_COMMIT = $sha
                }
            } finally {
                $ErrorActionPreference = $prevEap
            }
        }
        & cargo @cargoArgs
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }
    } finally {
        $env:DAWSU_GITHUB_CLIENT_ID = $client
        $env:DAWSU_REPORT_RELAY = $relay
        $env:DAWSU_BUILD_COMMIT = $oldCommit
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
if ($RequireApprovedPacks) {
    # Never pick a stale sidecar from a different target tree.
    $Vst3HostCandidates = @(Join-Path $TargetDir "release\dawsu_vst3_host.exe")
}
$Vst3HostExe = $Vst3HostCandidates | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1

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

if ($RequireVst3Host) {
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [IO.Compression.ZipFile]::OpenRead((Get-Item -LiteralPath $PortableZip).FullName)
    try {
        $wanted = @("dawsu.exe", "dawsu_vst3_host.exe", "portable.marker", "LICENSE", "README.md", "PRIVACY.md", "THIRD-PARTY-NOTICES.md")
        if (Compare-Object $wanted @($archive.Entries.FullName) -CaseSensitive) {
            throw "Unexpected portable ZIP contents."
        }
    } finally { $archive.Dispose() }
}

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
        # Recheck after compilation, immediately before ISCC reads the audio tree.
        if ($ApprovedPacksDir) { $packDefines = @(Get-ApprovedPackDefines $ApprovedPacksDir) }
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

if ($RequireApprovedPacks) {
    $wanted = @($PortableName, "dawsu-v$Version-windows-x64-setup.exe")
    $entries = @(Get-ChildItem -LiteralPath $OutputDir -Force)
    if ($entries.Count -ne 2 -or @($Artifacts).Count -ne 2 -or
        (Compare-Object $wanted $Artifacts.Name -CaseSensitive) -or
        ($Artifacts | Where-Object { !$_.Length })) {
        throw "Expected only fresh, nonempty Setup and portable ZIP artifacts."
    }
}

$SumLines = foreach ($artifact in $Artifacts) {
    $hash = (Get-FileHash -Algorithm SHA256 -Path $artifact.FullName).Hash.ToLowerInvariant()
    "$hash  $($artifact.Name)"
}

$SumsPath = Join-Path $OutputDir "SHA256SUMS.txt"
$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)
[System.IO.File]::WriteAllText($SumsPath, (($SumLines -join "`n") + "`n"), $Utf8NoBom)

Write-Host "==> Release artifacts ready in $OutputDir"
Get-Content $SumsPath | ForEach-Object { Write-Host "    $_" }
