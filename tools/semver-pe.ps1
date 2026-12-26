# Shared SemVer -> 4-part Windows PE numeric version conversion (`Major.Minor.Patch.Build`).
# Dot-sourced by tools/package-release.ps1 and tools/bump-version.ps1.
function ConvertTo-WindowsNumericVersion {
    param([Parameter(Mandatory)][string]$SemVer)
    # As in SemVer, a number never starts with a zero.
    $num = '0|[1-9]\d*'
    $id = "(?:$num|\d*[A-Za-z-][0-9A-Za-z-]*)"
    if ($SemVer -notmatch "^($num)\.($num)\.($num)(?:-($id(?:\.$id)*))?(?:\+([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?$") {
        throw "Invalid SemVer string '$SemVer' for Windows numeric version conversion."
    }
    [long]$major = 0
    [long]$minor = 0
    [long]$patch = 0
    if (-not [long]::TryParse($Matches[1], [ref]$major) -or
        -not [long]::TryParse($Matches[2], [ref]$minor) -or
        -not [long]::TryParse($Matches[3], [ref]$patch)) {
        throw "SemVer numeric component overflow in '$SemVer'."
    }
    $pre = $Matches[4]
    # Keep Windows PE build numbers strictly monotonic within Major.Minor.Patch:
    #   alpha.N -> N (0..9999), beta.N -> 10000+N, rc.N -> 20000+N, stable -> 30000.
    [long]$build = 30000
    if ($pre) {
        [long]$preNum = 0
        if ($pre -match '^alpha\.(\d+)$') {
            if (-not [long]::TryParse($Matches[1], [ref]$preNum) -or $preNum -ge 10000) {
                throw "Pre-release number out of supported 0..9999 range in '$SemVer'."
            }
            $build = $preNum
        } elseif ($pre -match '^beta\.(\d+)$') {
            if (-not [long]::TryParse($Matches[1], [ref]$preNum) -or $preNum -ge 10000) {
                throw "Pre-release number out of supported 0..9999 range in '$SemVer'."
            }
            $build = 10000 + $preNum
        } elseif ($pre -match '^rc\.(\d+)$') {
            if (-not [long]::TryParse($Matches[1], [ref]$preNum) -or $preNum -ge 10000) {
                throw "Pre-release number out of supported 0..9999 range in '$SemVer'."
            }
            $build = 20000 + $preNum
        } elseif ($pre -match '(\d+)') {
            if (-not [long]::TryParse($Matches[1], [ref]$preNum) -or $preNum -ge 10000) {
                throw "Pre-release number out of supported 0..9999 range in '$SemVer'."
            }
            $build = [math]::Max(1, $preNum)
        } else {
            $build = 1
        }
    }
    foreach ($part in @($major, $minor, $patch, $build)) {
        if ($part -lt 0 -or $part -gt 65535) {
            throw "Windows PE version component out of 0..65535 range in '$SemVer' ($major.$minor.$patch.$build)."
        }
    }
    return "$major.$minor.$patch.$build"
}
