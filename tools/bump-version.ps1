<#
.SYNOPSIS
    Updates the dawsu! SemVer version across all manifests, installer defaults, and docs.

.DESCRIPTION
    Accepts a single SemVer 2.0.0 string (for example `0.2.0-alpha.2` or `v0.2.0`), derives the
    4-part numeric Windows PE installer version automatically (`Major.Minor.Patch.Build`), updates
    every version-bearing file atomically with LF line endings, optionally refreshes `Cargo.lock`,
    and prints a summary diff.

.EXAMPLE
    pwsh tools/bump-version.ps1 0.2.0-alpha.2
    pwsh tools/bump-version.ps1 -Version 0.2.0 -DryRun
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory, Position = 0)]
    [string]$Version,
    [switch]$SkipLockfile,
    [switch]$DryRun
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$CleanVersion = $Version.Trim().TrimStart("v", "V")
if ($CleanVersion -notmatch '^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?(?:\+([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?$') {
    throw "Invalid SemVer version '$Version'. Expected MAJOR.MINOR.PATCH[-PRERELEASE][+BUILD] (e.g. 0.2.0-alpha.2)."
}

$major = [int]$Matches[1]
$minor = [int]$Matches[2]
$patch = [int]$Matches[3]
$pre = $Matches[4]

$build = 0
if ($pre) {
    if ($pre -match '^alpha\.(\d+)$') {
        $build = [int]$Matches[1]
    } elseif ($pre -match '^beta\.(\d+)$') {
        $build = 10000 + [int]$Matches[1]
    } elseif ($pre -match '^rc\.(\d+)$') {
        $build = 20000 + [int]$Matches[1]
    } elseif ($pre -match '(\d+)') {
        $build = [int]$Matches[1]
    } else {
        $build = 1
    }
}

foreach ($part in @($major, $minor, $patch, $build)) {
    if ($part -lt 0 -or $part -gt 65535) {
        throw "Derived Windows numeric version component out of 0..65535 range ($major.$minor.$patch.$build)."
    }
}
$NumericVersion = "$major.$minor.$patch.$build"

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)

function Write-TextAtomic {
    param(
        [Parameter(Mandatory)][string]$Path,
        [Parameter(Mandatory)][string]$Content
    )
    $normalized = $Content -replace "`r`n", "`n"
    $dir = Split-Path -Parent $Path
    $tmp = Join-Path $dir (".$(Split-Path -Leaf $Path).$PID.tmp")
    [System.IO.File]::WriteAllText($tmp, $normalized, $Utf8NoBom)
    Move-Item -LiteralPath $tmp -Destination $Path -Force
}

function Update-FileRegex {
    param(
        [Parameter(Mandatory)][string]$RelativePath,
        [Parameter(Mandatory)][string]$Pattern,
        [Parameter(Mandatory)][string]$Replacement,
        [Parameter(Mandatory)][string]$Label
    )
    $fullPath = Join-Path $RepoRoot $RelativePath
    if (-not (Test-Path -LiteralPath $fullPath)) {
        throw "Expected file not found: $RelativePath"
    }
    $original = [System.IO.File]::ReadAllText($fullPath)
    $regex = [regex]::new($Pattern, [System.Text.RegularExpressions.RegexOptions]::Multiline)
    if (-not $regex.IsMatch($original)) {
        throw "Could not find $Label pattern in $RelativePath"
    }
    $updated = $regex.Replace($original, $Replacement, 1)
    if ($updated -ne $original) {
        if ($DryRun) {
            Write-Host "[dry-run] Would update $RelativePath ($Label)"
        } else {
            Write-TextAtomic -Path $fullPath -Content $updated
            Write-Host "Updated $RelativePath ($Label)"
        }
        return $true
    }
    Write-Host "Unchanged $RelativePath ($Label)"
    return $false
}

Write-Host "==> Target SemVer:  $CleanVersion"
Write-Host "==> Windows PE ver: $NumericVersion"

$changed = @()

# 1. Root Cargo.toml ([workspace.package] version)
if (Update-FileRegex `
    -RelativePath "Cargo.toml" `
    -Pattern '(?s)(\[workspace\.package\]\r?\n(?:[^\[]*?\r?\n)?version\s*=\s*")[^"]+(")' `
    -Replacement "`${1}$CleanVersion`${2}" `
    -Label "workspace.package.version") {
    $changed += "Cargo.toml"
}

# 2. apps/tauri/tauri.conf.json
if (Update-FileRegex `
    -RelativePath "apps\tauri\tauri.conf.json" `
    -Pattern '("version"\s*:\s*")[^"]+(")' `
    -Replacement "`${1}$CleanVersion`${2}" `
    -Label "tauri.conf.json version") {
    $changed += "apps/tauri/tauri.conf.json"
}

# 3. apps/tauri/ui/package.json
if (Update-FileRegex `
    -RelativePath "apps\tauri\ui\package.json" `
    -Pattern '("version"\s*:\s*")[^"]+(")' `
    -Replacement "`${1}$CleanVersion`${2}" `
    -Label "ui package.json version") {
    $changed += "apps/tauri/ui/package.json"
}

# 4. apps/tauri/ui/package-lock.json (top-level + root package entry)
$lockPath = Join-Path $RepoRoot "apps\tauri\ui\package-lock.json"
if (Test-Path -LiteralPath $lockPath) {
    $lockOrig = [System.IO.File]::ReadAllText($lockPath)
    $lockUpdated = [regex]::Replace(
        $lockOrig,
        '(?s)(\A\{\r?\n\s*"name":\s*"dawsu-tauri-ui",\r?\n\s*"version":\s*")[^"]+(")',
        "`${1}$CleanVersion`${2}",
        1
    )
    $lockUpdated = [regex]::Replace(
        $lockUpdated,
        '(?s)("packages":\s*\{\r?\n\s*"":\s*\{\r?\n\s*"name":\s*"dawsu-tauri-ui",\r?\n\s*"version":\s*")[^"]+(")',
        "`${1}$CleanVersion`${2}",
        1
    )
    if ($lockUpdated -ne $lockOrig) {
        if ($DryRun) {
            Write-Host "[dry-run] Would update apps/tauri/ui/package-lock.json"
        } else {
            Write-TextAtomic -Path $lockPath -Content $lockUpdated
            Write-Host "Updated apps/tauri/ui/package-lock.json"
        }
        $changed += "apps/tauri/ui/package-lock.json"
    } else {
        Write-Host "Unchanged apps/tauri/ui/package-lock.json"
    }
}

# 5. installer/dawsu.iss (SemVer + Windows numeric PE version + example comment)
$issPath = Join-Path $RepoRoot "installer\dawsu.iss"
$issOrig = [System.IO.File]::ReadAllText($issPath)
$issUpdated = [regex]::Replace($issOrig, '/DMyAppVersion=[^\s]+', "/DMyAppVersion=$CleanVersion")
$issUpdated = [regex]::Replace($issUpdated, '/DMyAppNumericVersion=[^\s]+', "/DMyAppNumericVersion=$NumericVersion")
$issUpdated = [regex]::Replace($issUpdated, '(#define\s+MyAppVersion\s+")[^"]+(")', "`${1}$CleanVersion`${2}")
$issUpdated = [regex]::Replace($issUpdated, '(#define\s+MyAppNumericVersion\s+")[^"]+(")', "`${1}$NumericVersion`${2}")
if ($issUpdated -ne $issOrig) {
    if ($DryRun) {
        Write-Host "[dry-run] Would update installer/dawsu.iss"
    } else {
        Write-TextAtomic -Path $issPath -Content $issUpdated
        Write-Host "Updated installer/dawsu.iss"
    }
    $changed += "installer/dawsu.iss"
} else {
    Write-Host "Unchanged installer/dawsu.iss"
}

# 6. README.md release note banner
if (Update-FileRegex `
    -RelativePath "README.md" `
    -Pattern '(>\s*\*\*v)[^*]+(\*\*\s*\u2014)' `
    -Replacement "`${1}$CleanVersion`${2}" `
    -Label "README release banner") {
    $changed += "README.md"
}

# 7. docs/PRODUCT.md shipped version heading
if (Update-FileRegex `
    -RelativePath "docs\PRODUCT.md" `
    -Pattern '(Shipped in `v)[^`]+(`:)' `
    -Replacement "`${1}$CleanVersion`${2}" `
    -Label "docs/PRODUCT.md version") {
    $changed += "docs/PRODUCT.md"
}

# 8. docs/wiki/Reporting-Bugs.md example version
if (Update-FileRegex `
    -RelativePath "docs\wiki\Reporting-Bugs.md" `
    -Pattern '(\(for example `v)[^`]+(`\)\.)' `
    -Replacement "`${1}$CleanVersion`${2}" `
    -Label "docs/wiki/Reporting-Bugs.md example") {
    $changed += "docs/wiki/Reporting-Bugs.md"
}

# 9. .github/ISSUE_TEMPLATE/bug_report.yml example & placeholder
$bugPath = Join-Path $RepoRoot ".github\ISSUE_TEMPLATE\bug_report.yml"
$bugOrig = [System.IO.File]::ReadAllText($bugPath)
$bugUpdated = [regex]::Replace($bugOrig, '(\(for example `)[^`]+(`\)\.)', "`${1}$CleanVersion`${2}")
$bugUpdated = [regex]::Replace($bugUpdated, '(placeholder:\s*"v)[^"]+(")', "`${1}$CleanVersion`${2}")
if ($bugUpdated -ne $bugOrig) {
    if ($DryRun) {
        Write-Host "[dry-run] Would update .github/ISSUE_TEMPLATE/bug_report.yml"
    } else {
        Write-TextAtomic -Path $bugPath -Content $bugUpdated
        Write-Host "Updated .github/ISSUE_TEMPLATE/bug_report.yml"
    }
    $changed += ".github/ISSUE_TEMPLATE/bug_report.yml"
} else {
    Write-Host "Unchanged .github/ISSUE_TEMPLATE/bug_report.yml"
}

# 10. Refresh Cargo.lock for workspace packages
if (-not $SkipLockfile -and -not $DryRun) {
    Write-Host "==> Refreshing Cargo.lock (cargo update --workspace)..."
    Push-Location $RepoRoot
    try {
        & cargo update --workspace --offline
        if ($LASTEXITCODE -ne 0) {
            & cargo update --workspace
            if ($LASTEXITCODE -ne 0) { throw "cargo update --workspace failed with exit code $LASTEXITCODE" }
        }
    } finally {
        Pop-Location
    }
}

Write-Host ""
Write-Host "==> Summary diff:"
Push-Location $RepoRoot
try {
    & git diff --stat -- Cargo.toml Cargo.lock apps/tauri/tauri.conf.json apps/tauri/ui/package.json apps/tauri/ui/package-lock.json installer/dawsu.iss README.md docs/PRODUCT.md docs/wiki/Reporting-Bugs.md .github/ISSUE_TEMPLATE/bug_report.yml
} finally {
    Pop-Location
}
