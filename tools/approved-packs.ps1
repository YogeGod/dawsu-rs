# Read the reviewed list outside the audio tree. Never follow links during enumeration.
function Get-ApprovedPackDefines {
    param([string]$Directory)
    $root = Get-Item -LiteralPath $Directory -Force -ErrorAction Stop
    if ($root -isnot [IO.DirectoryInfo]) { throw "Expected a local pack directory." }
    for ($parent = $root; $null -ne $parent; $parent = $parent.Parent) {
        if ($parent.Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw "Reparse point in pack root: $parent"
        }
    }

    $manifest = Join-Path $PSScriptRoot "..\installer\approved-packs.sha256"
    $pin = "dbe67c56fddee7536b3ec5060d99581d73e22609c9bacad201eb3ce9bef91de4"
    if ((Get-FileHash -LiteralPath $manifest -Algorithm SHA256).Hash -ne $pin) {
        throw "Unapproved manifest digest."
    }
    $expected = [Collections.Generic.Dictionary[string,string]]::new([StringComparer]::Ordinal)
    $directories = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    $unique = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    foreach ($line in [IO.File]::ReadAllLines($manifest)) {
        if ($line -cnotmatch '^([a-f0-9]{64})  approved-packs/((?:Drums|Hitsounds)/[^\\:]+)$') {
            throw "Invalid manifest line: $line"
        }
        $relative = $Matches[2]
        $digest = $Matches[1]
        if ($relative -match '(^|/)(\.{1,2}|)(/|$)' -or !$unique.Add($relative)) {
            throw "Unsafe or duplicate pack path: $relative"
        }
        $expected.Add($relative, $digest)
        while ($relative.Contains('/')) {
            $relative = $relative.Substring(0, $relative.LastIndexOf('/'))
            [void]$directories.Add($relative)
        }
    }
    if ($expected.Count -ne 165 -or !$expected.ContainsKey("Hitsounds/CREDITS.md") -or
        !$expected.ContainsKey("Drums/CREDITS.md")) { throw "Incomplete pack manifest." }

    $pending = [Collections.Generic.Stack[IO.DirectoryInfo]]::new()
    $pending.Push($root)
    $prefix = $root.FullName.TrimEnd('\') + '\'
    while ($pending.Count) {
        foreach ($item in $pending.Pop().EnumerateFileSystemInfos()) {
            if (!$item.FullName.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase) -or
                $item.Attributes -band [IO.FileAttributes]::ReparsePoint -or
                $item.Name -match 'GGD|Get[ _-]*Good|Garstka|Gartska|One Kit Wonder') {
                throw "Excluded pack entry: $item"
            }
            $relative = $item.FullName.Substring($prefix.Length).Replace('\', '/')
            if ($item -is [IO.DirectoryInfo]) {
                if (!$directories.Contains($relative)) { throw "Unexpected pack directory: $relative" }
                $pending.Push($item)
            } else {
                if (!$expected.ContainsKey($relative)) { throw "Unexpected pack file: $relative" }
                if ((Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash -ne $expected[$relative]) {
                    throw "Altered pack file: $relative"
                }
                [void]$expected.Remove($relative)
            }
        }
    }
    if ($expected.Count) { throw "Missing approved pack files: $($expected.Count)" }
    "/DDrumsDir=$(Join-Path $root.FullName 'Drums')"
    "/DHitsoundsDir=$(Join-Path $root.FullName 'Hitsounds')"
}
