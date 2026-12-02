[CmdletBinding()]
param(
    [string]$BuildRoot = ""
)

$ErrorActionPreference = "Stop"

if ([string]::IsNullOrWhiteSpace($BuildRoot)) {
    $BuildRoot = if (-not [string]::IsNullOrWhiteSpace($env:DAWSU_BUILD_ROOT)) {
        $env:DAWSU_BUILD_ROOT
    } else {
        "E:\dawsu-build"
    }
}

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$Slug = ((Split-Path -Leaf $RepoRoot) -replace '[^a-zA-Z0-9._-]', '-')

$TargetDest = Join-Path $BuildRoot "wt\$Slug\target"
$TmpDir = Join-Path $BuildRoot "tmp"
$SccacheDir = Join-Path $BuildRoot "sccache"

foreach ($dir in @($TargetDest, $TmpDir, $SccacheDir)) {
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
}

function Normalize-WinPath([string]$PathValue) {
    return [IO.Path]::GetFullPath($PathValue).TrimEnd('\', '/')
}

function New-Junction([string]$LinkPath, [string]$DestPath) {
    & cmd /c mklink /J "$LinkPath" "$DestPath" | Out-Null
    if ($LASTEXITCODE -ne 0) {
        throw "mklink /J failed ($LASTEXITCODE): $LinkPath -> $DestPath"
    }
}

# 1. target/ junction
$TargetLink = Join-Path $RepoRoot "target"
$TargetItem = Get-Item -LiteralPath $TargetLink -Force -ErrorAction SilentlyContinue
$TargetStatus = ""
if ($null -eq $TargetItem) {
    New-Junction $TargetLink $TargetDest
    $TargetStatus = "linked -> $TargetDest"
} elseif ($TargetItem.Attributes -band [IO.FileAttributes]::ReparsePoint) {
    $curTarget = if ($TargetItem.Target) { ($TargetItem.Target | Select-Object -First 1) } else { $TargetDest }
    $TargetStatus = "kept junction -> $curTarget"
} elseif ((Normalize-WinPath $TargetLink) -eq (Normalize-WinPath $TargetDest)) {
    $TargetStatus = "in-place -> $TargetDest"
} else {
    Write-Warning "target/ already exists as a regular directory at $TargetLink; leaving intact."
    $TargetStatus = "regular dir (untouched)"
}

$SccacheCmd = Get-Command sccache -ErrorAction SilentlyContinue
$SccacheExe = if ($SccacheCmd) {
    $SccacheCmd.Source
} else {
    $WingetSccache = if (-not [string]::IsNullOrWhiteSpace($env:LOCALAPPDATA)) {
        Join-Path $env:LOCALAPPDATA "Microsoft\WinGet\Links\sccache.exe"
    } else {
        ""
    }
    if ($WingetSccache -and (Test-Path -LiteralPath $WingetSccache)) { $WingetSccache } else { "" }
}

$SccacheInfo = "not found (dir=$SccacheDir)"
if ($SccacheExe) {
    $prevEnvSccacheDir = $env:SCCACHE_DIR
    $prevPref = $ErrorActionPreference
    $env:SCCACHE_DIR = $SccacheDir
    $ErrorActionPreference = "Continue"
    try {
        & $SccacheExe --start-server 2>&1 | Out-Null
    } finally {
        $global:LASTEXITCODE = 0
        $ErrorActionPreference = $prevPref
        if ($null -eq $prevEnvSccacheDir) {
            Remove-Item Env:SCCACHE_DIR -ErrorAction SilentlyContinue
        } else {
            $env:SCCACHE_DIR = $prevEnvSccacheDir
        }
    }
    $SccacheInfo = "$SccacheExe (dir=$SccacheDir)"
}

$CargoTargetDir = if (-not [string]::IsNullOrWhiteSpace($env:CARGO_TARGET_DIR)) {
    $env:CARGO_TARGET_DIR
} else {
    $userTarget = [Environment]::GetEnvironmentVariable("CARGO_TARGET_DIR", "User")
    if (-not [string]::IsNullOrWhiteSpace($userTarget)) { $userTarget } else { "unset" }
}

$Libclang = if (-not [string]::IsNullOrWhiteSpace($env:LIBCLANG_PATH)) {
    $env:LIBCLANG_PATH
} else {
    "unset"
}

# 2. Propagate gitignored local agent notes from main repo root when missing in this worktree.
$LocalNotesStatus = @()
$prevPref = $ErrorActionPreference
$ErrorActionPreference = "Continue"
try {
    $gitLines = @(& git -C $RepoRoot rev-parse --path-format=absolute --git-common-dir 2>$null)
    $gitExit = $LASTEXITCODE
} finally {
    $ErrorActionPreference = $prevPref
}
$GitCommonDir = if ($gitExit -eq 0 -and $gitLines.Count -gt 0) { [string]$gitLines[0] } else { "" }
if (-not [string]::IsNullOrWhiteSpace($GitCommonDir)) {
    $MainRepoRoot = Split-Path -Parent $GitCommonDir.Trim()
    if (-not [string]::IsNullOrWhiteSpace($MainRepoRoot) -and (Normalize-WinPath $MainRepoRoot) -ne (Normalize-WinPath $RepoRoot)) {
        foreach ($localName in @("AGENTS.local.md", "CLAUDE.local.md")) {
            $srcFile = Join-Path $MainRepoRoot $localName
            $dstFile = Join-Path $RepoRoot $localName
            if ((Test-Path -LiteralPath $srcFile) -and -not (Test-Path -LiteralPath $dstFile)) {
                try {
                    New-Item -ItemType HardLink -Path $dstFile -Target $srcFile -ErrorAction Stop | Out-Null
                    $LocalNotesStatus += "${localName}=hardlinked"
                } catch {
                    Copy-Item -LiteralPath $srcFile -Destination $dstFile -Force
                    $LocalNotesStatus += "${localName}=copied"
                }
            }
        }
    }
}
$LocalNotesSummary = if ($LocalNotesStatus.Count -gt 0) { $LocalNotesStatus -join "," } else { "unchanged" }

Write-Output "setup-worktree: target=$TargetStatus | local=$LocalNotesSummary | CARGO_TARGET_DIR=$CargoTargetDir | sccache=$SccacheInfo | LIBCLANG_PATH=$Libclang"
