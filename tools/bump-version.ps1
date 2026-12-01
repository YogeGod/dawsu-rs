<#
.SYNOPSIS
    Updates the dawsu! SemVer version across all manifests, installer defaults, and docs.

.DESCRIPTION
    Accepts a single SemVer 2.0.0 string (for example `0.2.0-alpha.2` or `v0.2.0`), derives a
    strictly monotonic 4-part numeric Windows PE installer version (`Major.Minor.Patch.Build`),
    updates every version-bearing file atomically with LF line endings, optionally refreshes
    `Cargo.lock`, and prints a summary diff.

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

[long]$major = 0
[long]$minor = 0
[long]$patch = 0
if (-not [long]::TryParse($Matches[1], [ref]$major) -or
    -not [long]::TryParse($Matches[2], [ref]$minor) -or
    -not [long]::TryParse($Matches[3], [ref]$patch)) {
    throw "SemVer numeric component overflow in '$Version'."
}

$pre = $Matches[4]
# Keep Windows PE build numbers strictly monotonic within Major.Minor.Patch:
#   alpha.N -> N (0..9999), beta.N -> 10000+N, rc.N -> 20000+N, stable -> 30000.
[long]$build = 30000
if ($pre) {
    [long]$preNum = 0
    if ($pre -match '^alpha\.(\d+)$') {
        if (-not [long]::TryParse($Matches[1], [ref]$preNum) -or $preNum -ge 10000) {
            throw "Pre-release number out of supported 0..9999 range in '$Version'."
        }
        $build = $preNum
    } elseif ($pre -match '^beta\.(\d+)$') {
        if (-not [long]::TryParse($Matches[1], [ref]$preNum) -or $preNum -ge 10000) {
            throw "Pre-release number out of supported 0..9999 range in '$Version'."
        }
        $build = 10000 + $preNum
    } elseif ($pre -match '^rc\.(\d+)$') {
        if (-not [long]::TryParse($Matches[1], [ref]$preNum) -or $preNum -ge 10000) {
            throw "Pre-release number out of supported 0..9999 range in '$Version'."
        }
        $build = 20000 + $preNum
    } elseif ($pre -match '(\d+)') {
        if (-not [long]::TryParse($Matches[1], [ref]$preNum) -or $preNum -ge 10000) {
            throw "Pre-release number out of supported 0..9999 range in '$Version'."
        }
        $build = [math]::Max(1, $preNum)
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
    try {
        [System.IO.File]::WriteAllText($tmp, $normalized, $Utf8NoBom)
        Move-Item -LiteralPath $tmp -Destination $Path -Force
    } catch {
        if (Test-Path -LiteralPath $tmp) {
            Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
        }
        throw
    }
}

function Update-FilePatterns {
    param(
        [Parameter(Mandatory)][string]$RelativePath,
        [Parameter(Mandatory)][array]$Rules
    )
    $fullPath = Join-Path $RepoRoot $RelativePath
    if (-not (Test-Path -LiteralPath $fullPath)) {
        throw "Expected file not found: $RelativePath"
    }
    $original = [System.IO.File]::ReadAllText($fullPath)
    $current = $original
    foreach ($rule in $Rules) {
        $rx = [regex]::new($rule.Pattern, [System.Text.RegularExpressions.RegexOptions]::Multiline)
        if (-not $rx.IsMatch($current)) {
            throw "Could not find $($rule.Label) pattern in $RelativePath"
        }
        if ($rule.ContainsKey("FirstOnly") -and -not $rule.FirstOnly) {
            $current = $rx.Replace($current, $rule.Replacement)
        } else {
            $current = $rx.Replace($current, $rule.Replacement, 1)
        }
    }
    if ($current -ne $original) {
        if ($DryRun) {
            Write-Host "[dry-run] Would update $RelativePath"
        } else {
            Write-TextAtomic -Path $fullPath -Content $current
            Write-Host "Updated $RelativePath"
        }
        return $true
    }
    Write-Host "Unchanged $RelativePath"
    return $false
}

Write-Host "==> Target SemVer:  $CleanVersion"
Write-Host "==> Windows PE ver: $NumericVersion"

# 1. Root Cargo.toml ([workspace.package] version)
[void](Update-FilePatterns -RelativePath "Cargo.toml" -Rules @(
    @{
        Label = "workspace.package.version"
        Pattern = '(?s)(\[workspace\.package\]\r?\n(?:[^\[]*?\r?\n)?version\s*=\s*")[^"]+(")'
        Replacement = "`${1}$CleanVersion`${2}"
    }
))

# 1b. apps/native/Cargo.toml (inherits version.workspace = true, or updates explicit version if present)
$NativeCargoPath = Join-Path $RepoRoot "apps\native\Cargo.toml"
if (Test-Path -LiteralPath $NativeCargoPath) {
    $nativeToml = [System.IO.File]::ReadAllText($NativeCargoPath)
    if ($nativeToml -match '(?m)^version\.workspace\s*=\s*true\b') {
        Write-Host "Verified apps\native\Cargo.toml (inherits workspace version $CleanVersion)"
    } else {
        [void](Update-FilePatterns -RelativePath "apps\native\Cargo.toml" -Rules @(
            @{
                Label = "apps/native/Cargo.toml version"
                Pattern = '(?m)^(\s*version\s*=\s*")[^"]+(")'
                Replacement = "`${1}$CleanVersion`${2}"
            }
        ))
    }
}

# 2. apps/tauri/tauri.conf.json
[void](Update-FilePatterns -RelativePath "apps\tauri\tauri.conf.json" -Rules @(
    @{
        Label = "tauri.conf.json version"
        Pattern = '("version"\s*:\s*")[^"]+(")'
        Replacement = "`${1}$CleanVersion`${2}"
    }
))

# 3. apps/tauri/ui/package.json
[void](Update-FilePatterns -RelativePath "apps\tauri\ui\package.json" -Rules @(
    @{
        Label = "ui package.json version"
        Pattern = '("version"\s*:\s*")[^"]+(")'
        Replacement = "`${1}$CleanVersion`${2}"
    }
))

# 4. apps/tauri/ui/package-lock.json (top-level + root package entry)
[void](Update-FilePatterns -RelativePath "apps\tauri\ui\package-lock.json" -Rules @(
    @{
        Label = "package-lock.json top-level version"
        Pattern = '(?s)(\A\{\r?\n\s*"name":\s*"dawsu-tauri-ui",\r?\n\s*"version":\s*")[^"]+(")'
        Replacement = "`${1}$CleanVersion`${2}"
    },
    @{
        Label = "package-lock.json root package version"
        Pattern = '(?s)("packages":\s*\{\r?\n\s*"":\s*\{\r?\n\s*"name":\s*"dawsu-tauri-ui",\r?\n\s*"version":\s*")[^"]+(")'
        Replacement = "`${1}$CleanVersion`${2}"
    }
))

# 5. installer/dawsu.iss (SemVer + Windows numeric PE version + header comment)
[void](Update-FilePatterns -RelativePath "installer\dawsu.iss" -Rules @(
    @{
        Label = "ISCC comment MyAppVersion"
        Pattern = '/DMyAppVersion=[^\s]+'
        Replacement = "/DMyAppVersion=$CleanVersion"
        FirstOnly = $false
    },
    @{
        Label = "ISCC comment MyAppNumericVersion"
        Pattern = '/DMyAppNumericVersion=[^\s]+'
        Replacement = "/DMyAppNumericVersion=$NumericVersion"
        FirstOnly = $false
    },
    @{
        Label = "MyAppVersion define"
        Pattern = '(#define\s+MyAppVersion\s+")[^"]+(")'
        Replacement = "`${1}$CleanVersion`${2}"
    },
    @{
        Label = "MyAppNumericVersion define"
        Pattern = '(#define\s+MyAppNumericVersion\s+")[^"]+(")'
        Replacement = "`${1}$NumericVersion`${2}"
    }
))

# 6. README.md release note banner
[void](Update-FilePatterns -RelativePath "README.md" -Rules @(
    @{
        Label = "README release banner"
        Pattern = '(>\s*\*\*v)[^*]+(\*\*\s*\u2014)'
        Replacement = "`${1}$CleanVersion`${2}"
    }
))

# 7. docs/PRODUCT.md shipped version heading
[void](Update-FilePatterns -RelativePath "docs\PRODUCT.md" -Rules @(
    @{
        Label = "docs/PRODUCT.md version"
        Pattern = '(Shipped in `v)[^`]+(`:)'
        Replacement = "`${1}$CleanVersion`${2}"
    }
))

# 8. docs/wiki/Reporting-Bugs.md example version
[void](Update-FilePatterns -RelativePath "docs\wiki\Reporting-Bugs.md" -Rules @(
    @{
        Label = "docs/wiki/Reporting-Bugs.md example"
        Pattern = '(\(for example `v)[^`]+(`\)\.)'
        Replacement = "`${1}$CleanVersion`${2}"
    }
))

# 9. .github/ISSUE_TEMPLATE/bug_report.yml example & placeholder
[void](Update-FilePatterns -RelativePath ".github\ISSUE_TEMPLATE\bug_report.yml" -Rules @(
    @{
        Label = "bug_report.yml example"
        Pattern = '(\(for example `)[^`]+(`\)\.)'
        Replacement = "`${1}$CleanVersion`${2}"
    },
    @{
        Label = "bug_report.yml placeholder"
        Pattern = '(placeholder:\s*"v)[^"]+(")'
        Replacement = "`${1}$CleanVersion`${2}"
    }
))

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
    & git diff --stat -- Cargo.toml Cargo.lock apps/native/Cargo.toml apps/tauri/tauri.conf.json apps/tauri/ui/package.json apps/tauri/ui/package-lock.json installer/dawsu.iss README.md docs/PRODUCT.md docs/wiki/Reporting-Bugs.md .github/ISSUE_TEMPLATE/bug_report.yml
} finally {
    Pop-Location
}
