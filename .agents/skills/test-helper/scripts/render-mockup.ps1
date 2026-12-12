<#
.SYNOPSIS
  Renders <IdeaDir>\mockup.html to <IdeaDir>\mockup.png with a headless Edge or Chrome
  (GUI Test Helper, plan 3.7). Falls back to HTML only when no browser is found.

.DESCRIPTION
  1. Refuses (exit 2) when mockup.html is missing, or when mockup.html or dawsu-tokens.css names
     a network URL (http://, https://, or // after a quote or a parenthesis).
  2. Looks for browsers: -Browser if given; else App Paths\msedge.exe in the registry (machine,
     then user), Edge in both Program Files folders, then the same for Chrome.
  3. No browser (or -NoBrowser): prints {"html_only":true,...} and exits 0.
  4. Tries each browser in that order until one makes the picture. Each try runs the browser
     twice with a fresh --user-data-dir (so it never hands off to an Edge the owner has open)
     and the network extras off: --dump-dom to read the page's font probe (data-fonts="ok" when
     Inter and Roboto Mono loaded from the data: URIs), then --screenshot. Each run waits at
     most -TimeoutSec; on a timeout only that process tree is stopped.
  5. Prints one JSON line: png, html_only, browser, fonts, width, height, scale (and skipped:
     the browsers that failed first). Exit 0 when the PNG was made, 1 when every browser failed
     (the caller then sends the mockup as HTML only).

  The PNG can still show an error page: look at it before sending mockup_ready.

.EXAMPLE
  pwsh -NoProfile -File .agents/skills/test-helper/scripts/render-mockup.ps1 -IdeaDir "$env:LOCALAPPDATA\dawsu-rs\test-helper\ideas\20261211T045700123Z" -Scale 1.25
#>
param(
    [Parameter(Mandatory = $true)] [string] $IdeaDir,
    [int] $Width = 1280,
    [int] $Height = 800,
    [double] $Scale = 1.0,
    [string] $Browser = '',
    [switch] $NoBrowser,
    [int] $TimeoutSec = 60
)
$ErrorActionPreference = 'Stop'

function Write-Result([hashtable] $Result) {
    Write-Output ($Result | ConvertTo-Json -Compress)
}

$idea = (Resolve-Path -LiteralPath $IdeaDir).ProviderPath
$html = Join-Path $idea 'mockup.html'
if (-not (Test-Path -LiteralPath $html -PathType Leaf)) {
    Write-Result @{ error = "no mockup.html in $idea" }
    exit 2
}
$forms = @('http://', 'https://', '"//', "'//", '(//')
foreach ($name in @('mockup.html', 'dawsu-tokens.css')) {
    $path = Join-Path $idea $name
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { continue }
    $text = [IO.File]::ReadAllText($path).ToLowerInvariant()
    foreach ($form in $forms) {
        if ($text.Contains($form)) {
            Write-Result @{ error = "$name names a network URL ($form); a mockup loads nothing from the network" }
            exit 2
        }
    }
}

function Find-Browser {
    $candidates = New-Object System.Collections.Generic.List[string]
    foreach ($exe in @('msedge.exe', 'chrome.exe')) {
        foreach ($hive in @('HKLM:', 'HKCU:')) {
            $key = "$hive\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\$exe"
            try {
                $value = (Get-ItemProperty -LiteralPath $key -ErrorAction Stop).'(default)'
                if ($value) { $candidates.Add($value.Trim('"')) }
            } catch { }
        }
        if ($exe -eq 'msedge.exe') {
            $candidates.Add("${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe")
            $candidates.Add("$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe")
        } else {
            $candidates.Add("$env:ProgramFiles\Google\Chrome\Application\chrome.exe")
            $candidates.Add("${env:ProgramFiles(x86)}\Google\Chrome\Application\chrome.exe")
            $candidates.Add("$env:LOCALAPPDATA\Google\Chrome\Application\chrome.exe")
        }
    }
    $found = New-Object System.Collections.Generic.List[string]
    foreach ($candidate in $candidates) {
        if (-not $candidate -or -not (Test-Path -LiteralPath $candidate -PathType Leaf)) { continue }
        $full = [IO.Path]::GetFullPath($candidate)
        if (-not ($found -contains $full)) { $found.Add($full) }
    }
    return $found.ToArray()
}

$browsers = @()
if (-not $NoBrowser) {
    if ($Browser) {
        if (Test-Path -LiteralPath $Browser -PathType Leaf) { $browsers = @($Browser) }
    } else {
        $browsers = @(Find-Browser)
    }
}
if ($browsers.Count -eq 0) {
    Write-Result @{ html_only = $true; png = $null; browser = $null; fonts = 'unknown'; reason = 'no Edge or Chrome found' }
    exit 0
}

# Runs the browser once; returns @{ code; out; err } or $null on a timeout.
function Invoke-Browser([string] $Exe, [string[]] $Arguments) {
    $psi = New-Object System.Diagnostics.ProcessStartInfo $Exe
    foreach ($a in $Arguments) { $psi.ArgumentList.Add($a) }
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $process = [System.Diagnostics.Process]::Start($psi)
    $out = $process.StandardOutput.ReadToEndAsync()
    $err = $process.StandardError.ReadToEndAsync()
    if (-not $process.WaitForExit($TimeoutSec * 1000)) {
        try { $process.Kill($true) } catch { }
        return $null
    }
    $process.WaitForExit()
    return @{ code = $process.ExitCode; out = $out.Result; err = $err.Result }
}

$tempRoot = if ($env:TEMP) { $env:TEMP } else { [IO.Path]::GetTempPath() }
$png = Join-Path $idea 'mockup.png'
$url = ([System.Uri] $html).AbsoluteUri
$scaleText = $Scale.ToString([System.Globalization.CultureInfo]::InvariantCulture)
# A failed run must not leave an older picture behind.
if (Test-Path -LiteralPath $png) { Remove-Item -LiteralPath $png -Force }

# Tries one browser with its own fresh profile; returns @{ made; fonts; reason }.
function Invoke-Render([string] $Exe) {
    $userData = Join-Path $tempRoot ("dawsu-mockup-" + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $userData | Out-Null
    $common = @(
        '--headless=new',
        "--user-data-dir=$userData",
        '--no-first-run',
        '--no-default-browser-check',
        '--disable-extensions',
        '--disable-sync',
        '--disable-background-networking',
        '--disable-component-update',
        '--hide-scrollbars',
        "--window-size=$Width,$Height",
        '--virtual-time-budget=3000',
        "--force-device-scale-factor=$scaleText"
    )
    try {
        $fonts = 'unknown'
        $dom = Invoke-Browser $Exe ($common + @('--dump-dom', $url))
        if ($dom -and $dom.out -match 'data-fonts="(\w+)"') { $fonts = $Matches[1] }
        $shot = Invoke-Browser $Exe ($common + @("--screenshot=$png", $url))
        $made = (Test-Path -LiteralPath $png -PathType Leaf) -and ((Get-Item -LiteralPath $png).Length -gt 8)
        $reason = $null
        if (-not $made) {
            $reason = if ($null -eq $shot) { "did not finish in $TimeoutSec s" } else { "made no picture (exit $($shot.code))" }
        }
        return @{ made = $made; fonts = $fonts; reason = $reason }
    } finally {
        # Our own profile folder only; the browser may still hold it for a moment.
        for ($i = 0; $i -lt 5 -and (Test-Path -LiteralPath $userData); $i++) {
            try { Remove-Item -LiteralPath $userData -Recurse -Force -ErrorAction Stop } catch { Start-Sleep -Milliseconds 300 }
        }
    }
}

# Edge first, then Chrome. A browser can exit 0 with no picture (seen 2026-12-11: Edge 158
# with its startup-boost process running), so a failure moves on to the next one.
$failures = New-Object System.Collections.Generic.List[string]
foreach ($exe in $browsers) {
    $run = Invoke-Render $exe
    if ($run.made) {
        $result = @{ html_only = $false; png = $png; browser = $exe; fonts = $run.fonts; width = $Width; height = $Height; scale = $Scale }
        if ($failures.Count -gt 0) { $result.skipped = $failures.ToArray() }
        Write-Result $result
        exit 0
    }
    $failures.Add("$exe $($run.reason)")
}
Write-Result @{ html_only = $false; png = $null; browser = $null; fonts = 'unknown'; reason = ($failures -join '; ') }
exit 1
