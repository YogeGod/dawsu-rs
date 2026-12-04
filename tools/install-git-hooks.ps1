# Installs tools/git-hooks/pre-commit into this repo's hooks folder.
# Never sets core.hooksPath: that would switch off Ravenseat's pre-push block.
param([switch]$Force)
$ErrorActionPreference = 'Stop'

$src = Join-Path $PSScriptRoot 'git-hooks/pre-commit'
Push-Location $PSScriptRoot
try {
    # --git-path follows linked worktrees to the shared hooks folder; it may be relative to tools/.
    $rel = git rev-parse --git-path hooks/pre-commit
    if ($LASTEXITCODE -ne 0) { throw 'git rev-parse failed: run inside the dawsu-rs repo' }
    $dest = [IO.Path]::GetFullPath([IO.Path]::Combine($PSScriptRoot, $rel))
} finally {
    Pop-Location
}

# LF only: sh chokes on CRLF if autocrlf rewrote the checkout.
$text = (Get-Content -Raw -LiteralPath $src) -replace "`r`n", "`n"
if ((Test-Path -LiteralPath $dest) -and -not $Force) {
    $old = (Get-Content -Raw -LiteralPath $dest) -replace "`r`n", "`n"
    if ($old -ne $text) { throw "$dest exists with other content; rerun with -Force to replace it" }
}
New-Item -ItemType Directory -Force (Split-Path $dest) | Out-Null
[IO.File]::WriteAllText($dest, $text, (New-Object Text.UTF8Encoding $false))
Write-Output "Installed pre-commit hook: $dest"
