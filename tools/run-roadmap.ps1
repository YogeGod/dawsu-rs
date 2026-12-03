#Requires -Version 7.0
param(
    [int]$MaxSlices = 5,
    [int]$MaxTurnsPerSlice = 45,
    [string]$StartAt = "",
    [switch]$DryRun
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

if ($env:ANTHROPIC_API_KEY) {
    Write-Warning "ANTHROPIC_API_KEY is set! Unsetting for this run so claude -p uses subscription limits."
    Remove-Item Env:ANTHROPIC_API_KEY
}

$RepoRoot  = (Resolve-Path "$PSScriptRoot/..").Path
Set-Location $RepoRoot

$TasksFile = Join-Path $RepoRoot "roadmap-tasks.json"
$ExecDoc   = Join-Path $RepoRoot "EXECUTION-ROADMAP.md"
$LogDir    = Join-Path $RepoRoot ".claude/state/run-logs"
New-Item -ItemType Directory -Force -Path $LogDir | Out-Null

if (-not (Test-Path $TasksFile) -or -not (Test-Path $ExecDoc)) {
    throw "Missing roadmap-tasks.json or EXECUTION-ROADMAP.md in $RepoRoot"
}

$consecutiveFailures = @{}
$slicesCompleted = 0
$minIndex = 0

if ($StartAt) {
    $initLedger = Get-Content $TasksFile -Raw | ConvertFrom-Json
    $idx = [Array]::FindIndex($initLedger.tasks, [Predicate[object]]{ param($t) $t.id -eq $StartAt })
    if ($idx -lt 0) { throw "StartAt slice '$StartAt' not found in roadmap-tasks.json" }
    $minIndex = $idx
}

for ($iter = 1; $iter -le $MaxSlices; $iter++) {
    $dirty = git status --porcelain
    if ($dirty) {
        throw "Working tree is dirty before slice start. Inspect/commit or reset manually:`n$dirty"
    }

    $ledger = Get-Content $TasksFile -Raw | ConvertFrom-Json
    $task = $null
    for ($i = $minIndex; $i -lt $ledger.tasks.Count; $i++) {
        if (-not $ledger.tasks[$i].passes) {
            $task = $ledger.tasks[$i]
            break
        }
    }

    if ($null -eq $task) {
        Write-Host "ALL ROADMAP SLICES PASSED. v2.0.0 execution complete!" -ForegroundColor Green
        exit 0
    }

    $taskId = $task.id
    $model  = if ($task.model) { $task.model } else { "opus" }
    $effort = if ($task.effort) { $task.effort } else { "medium" }

    Write-Host "`n[$iter/$MaxSlices] Starting slice $taskId ($($task.title)) | model=$model effort=$effort" -ForegroundColor Cyan

    $prompt = @"
Read EXECUTION-ROADMAP.md, claude-progress.txt, and roadmap-tasks.json.
Execute ONLY slice $taskId ($($task.title)).
Follow the mandatory Slice Execution Protocol in EXECUTION-ROADMAP.md strictly:
1. Run baseline orientation (`git log --oneline -10` + targeted check).
2. Delegate crate discovery to `crate-scout` if touching unfamiliar modules.
3. Implement ONLY slice $taskId respecting all ADR 0024, audio-clock, .osu v14, and osu! RC guardrails.
4. Run all verification commands listed for $taskId and fix every failure.
5. Invoke `spec-auditor` on your diff; fix any blocking defects until `VERDICT: PASS`.
6. Update `roadmap-tasks.json` (set `passes: true` for $taskId ONLY; never edit criteria) and append verified results to `claude-progress.txt`.
7. Create ONE atomic commit: `feat($taskId): <short summary>` (or `fix($taskId): ...`).
Stop immediately after committing slice $taskId.
"@

    if ($DryRun) {
        Write-Host "[DryRun] Would invoke claude -p --model $model --effort $effort for $taskId"
        exit 0
    }

    $beforeSha = (git rev-parse HEAD).Trim()
    $stamp = Get-Date -Format "yyyyMMdd-HHmmss"
    $logFile = Join-Path $LogDir "$stamp-$taskId.jsonl"

    & claude -p $prompt `
        --model $model `
        --effort $effort `
        --max-turns $MaxTurnsPerSlice `
        --permission-mode auto `
        --permission-prompts none `
        --output-format stream-json `
        --verbose 2>&1 | Tee-Object -FilePath $logFile

    $exitCode = $LASTEXITCODE
    $afterSha = (git rev-parse HEAD).Trim()
    $updatedLedger = Get-Content $TasksFile -Raw | ConvertFrom-Json
    $updatedTask = $updatedLedger.tasks | Where-Object { $_.id -eq $taskId } | Select-Object -First 1

    if ($exitCode -eq 0 -and $updatedTask.passes -eq $true -and $afterSha -ne $beforeSha) {
        Write-Host "Slice $taskId PASSED and committed ($afterSha)." -ForegroundColor Green
        $consecutiveFailures[$taskId] = 0
        $slicesCompleted++
        continue
    }

    $tailText = (Get-Content $logFile -Tail 25) -join "`n"
    if ($tailText -match 'usage limit|session limit|weekly limit|rate_limit|resets ') {
        Write-Warning "Subscription usage/rate limit hit during $taskId. Rolling back partial uncommitted work and pausing cleanly (exit 75)."
        git reset --hard $beforeSha
        exit 75
    }

    $fails = ($consecutiveFailures[$taskId] ?? 0) + 1
    $consecutiveFailures[$taskId] = $fails
    Write-Warning "Slice $taskId did NOT cleanly pass (exit=$exitCode, passes=$($updatedTask.passes), shaChanged=$($afterSha -ne $beforeSha), attempt=$fails/2)."
    if ($fails -ge 2) {
        throw "Gutter detector tripped: slice $taskId failed twice consecutively. Inspect $logFile and git status."
    }
    # Tracked changes only; untracked files are left for manual inspection (no git clean).
    git reset --hard $beforeSha
}

Write-Host "Reached MaxSlices=$MaxSlices cleanly ($slicesCompleted completed). Re-run to continue." -ForegroundColor Yellow