#Requires -Version 7.0
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$Root = (Get-Location).Path
Write-Host "Generating dawsu-rs Opus 5.5 autonomous harness in $Root..." -ForegroundColor Cyan

function Write-FileUtf8([string]$RelPath, [string]$Content) {
    $FullPath = Join-Path $Root $RelPath
    $Dir = Split-Path -Parent $FullPath
    if ($Dir -and -not (Test-Path $Dir)) { New-Item -ItemType Directory -Force -Path $Dir | Out-Null }
    [System.IO.File]::WriteAllText($FullPath, $Content.Replace("`r`n", "`n"), (New-Object System.Text.UTF8Encoding($false)))
    Write-Host "  wrote $RelPath" -ForegroundColor DarkGray
}

function Append-LinesIfMissing([string]$RelPath, [string[]]$Lines) {
    $FullPath = Join-Path $Root $RelPath
    $Existing = if (Test-Path $FullPath) { Get-Content $FullPath -Raw } else { "" }
    $ToAdd = @()
    foreach ($Line in $Lines) {
        if ($Existing -notmatch [regex]::Escape($Line)) { $ToAdd += $Line }
    }
    if ($ToAdd.Count -gt 0) {
        $Prefix = if ($Existing -and -not $Existing.EndsWith("`n")) { "`n" } else { "" }
        Add-Content -Path $FullPath -Value ($Prefix + ($ToAdd -join "`n")) -Encoding utf8NoBOM
        Write-Host "  updated $RelPath" -ForegroundColor DarkGray
    }
}

# 1. Cargo & Nextest configs
Write-FileUtf8 ".cargo/config.toml" @'
[target.x86_64-pc-windows-msvc]
rustflags = ["-C", "linker=rust-lld"]
'@

Write-FileUtf8 ".config/nextest.toml" @'
[test-groups.gpu]
max-threads = 1

[profile.default]
status-level = "fail"
final-status-level = "fail"
failure-output = "immediate-final"
retries = 0

[[profile.default.overrides]]
filter = 'package(dawsu-native) and test(/kittest|snapshot|render/)'
test-group = "gpu"
slow-timeout = { period = "60s", terminate-after = 2 }
'@

Append-LinesIfMissing ".gitignore" @(
    ".claude/worktrees/",
    ".claude/state/",
    "**/tests/snapshots/**/*.diff.png",
    "**/tests/snapshots/**/*.new.png"
)
Append-LinesIfMissing ".gitattributes" @("*.sh text eol=lf")

# 2. Claude Code Settings
Write-FileUtf8 ".claude/settings.json" @'
{
  "enabledPlugins": {
    "rust-analyzer-lsp@claude-plugins-official": true,
    "ravenseat@ravenseat": true
  },
  "extraKnownMarketplaces": {
    "ravenseat": {
      "source": {
        "source": "github",
        "repo": "vegardjorg/ravenseat"
      }
    }
  },
  "permissions": {
    "denyInsteadOfPrompting": true,
    "deny": [
      "Read(./target/**/*)",
      "Read(./.claude/worktrees/**/*)",
      "Read(./assets/osu-defaults-cc-by-nc/**/*)",
      "Edit(./assets/osu-defaults-cc-by-nc/**/*)",
      "Write(./assets/osu-defaults-cc-by-nc/**/*)",
      "Bash(rm -rf /*)",
      "Bash(git push --force*)",
      "Bash(git reset --hard origin/*)"
    ]
  },
  "hooks": {
    "SessionStart": [
      {
        "matcher": "startup|resume|clear|compact",
        "hooks": [
          {
            "type": "command",
            "command": "node",
            "args": ["${CLAUDE_PROJECT_DIR}/.claude/hooks/reinject-state.mjs"],
            "timeout": 10
          }
        ]
      }
    ],
    "PreToolUse": [
      {
        "matcher": "Bash|PowerShell",
        "hooks": [
          {
            "type": "command",
            "command": "node",
            "args": ["${CLAUDE_PROJECT_DIR}/.claude/hooks/filter-cargo-output.mjs"],
            "timeout": 10
          }
        ]
      }
    ],
    "Stop": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "node",
            "args": ["${CLAUDE_PROJECT_DIR}/.claude/hooks/stop-verify-gate.mjs"],
            "timeout": 180
          }
        ]
      }
    ]
  },
  "worktree": {
    "baseRef": "head"
  },
  "subagentPromptCacheTtl": "1h",
  "autoCompactWindow": 300000,
  "env": {
    "CLAUDE_CODE_MAX_SUBAGENT_SPAWN_DEPTH": "1"
  }
}
'@

# 3. Exec-Form Node Hooks
Write-FileUtf8 ".claude/hooks/filter-cargo-output.mjs" @'
import { readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

let payload;
try {
  let raw = readFileSync(0, 'utf8');
  if (raw.charCodeAt(0) === 0xfeff) raw = raw.slice(1);
  payload = JSON.parse(raw);
} catch (err) {
  process.stderr.write(`filter-cargo-output.mjs parse error: ${err.message}\n`);
  process.exit(2);
}

const toolName = String(payload.tool_name ?? '');
const cmd = String(payload.tool_input?.command ?? '').trim();

if (/\b(rm\s+-rf\s+target|cargo\s+clean|git\s+push\s+--force|git\s+push\s+-f)\b/i.test(cmd)) {
  process.stderr.write(
    'Blocked by hook: do not run cargo clean, rm -rf target, or force-push during autonomous execution.\n'
  );
  process.exit(2);
}

const isSimpleCargo =
  /^cargo\s+(check|clippy|test|nextest\s+run)\b/.test(cmd) &&
  !/[;&|<>`$\r\n]/.test(cmd);

if (!isSimpleCargo) {
  process.stdout.write('{}');
  process.exit(0);
}

const logFile = join(tmpdir(), `dawsu-cargo-${Date.now()}.log`).replace(/\\/g, '/');
let wrapped;

if (toolName === 'PowerShell') {
  wrapped =
    `$log = '${logFile}'; ` +
    `${cmd} 2>&1 | Tee-Object -FilePath $log | Select-String -Pattern '(^error|error\\[|FAILED|panicked at|test result:|warning:.*-D warnings)' -Context 0,3 | Select-Object -First 80; ` +
    `$code = $LASTEXITCODE; Write-Output "[exit $code | full log: $log]"; exit $code`;
} else {
  wrapped =
    `f='${logFile}'; ${cmd} > "$f" 2>&1; s=$?; ` +
    `if [ $s -ne 0 ]; then grep -E -A 3 '(^error|error\\[|FAILED|panicked at|test result:)' "$f" | head -n 90; ` +
    `else tail -n 15 "$f"; fi; ` +
    `echo "[exit $s | full log: $f]"; exit $s`;
}

process.stdout.write(
  JSON.stringify({
    hookSpecificOutput: {
      hookEventName: 'PreToolUse',
      updatedInput: { ...payload.tool_input, command: wrapped },
    },
  })
);
process.exit(0);
'@

Write-FileUtf8 ".claude/hooks/reinject-state.mjs" @'
import { execSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

const root = process.env.CLAUDE_PROJECT_DIR || process.cwd();
const lines = ['=== SESSION CONTEXT (auto, .claude/hooks/reinject-state.mjs) ==='];

try {
  const branch = execSync('git branch --show-current', { cwd: root, encoding: 'utf8' }).trim();
  const status = execSync('git status --short', { cwd: root, encoding: 'utf8' }).trim();
  const log = execSync('git log --oneline -5', { cwd: root, encoding: 'utf8' }).trim();
  lines.push(`Branch: ${branch}`, `Recent commits:\n${log}`, `Working tree:\n${status || '(clean)'}`);
} catch {
  lines.push('Git state unavailable.');
}

const progressPath = join(root, 'claude-progress.txt');
if (existsSync(progressPath)) {
  const tail = readFileSync(progressPath, 'utf8').split(/\r?\n/).slice(-35).join('\n');
  lines.push(`Last progress ledger entries:\n${tail}`);
}

const tasksPath = join(root, 'roadmap-tasks.json');
if (existsSync(tasksPath)) {
  try {
    const data = JSON.parse(readFileSync(tasksPath, 'utf8'));
    const next = (data.tasks || []).find((t) => !t.passes);
    if (next) lines.push(`Active/Next incomplete slice: ${next.id} — ${next.title}`);
  } catch {
    lines.push('Warning: roadmap-tasks.json failed to parse!');
  }
}

// Plan docs this branch touched (paths only; Claude reads one when needed).
try {
  const plans = execSync('git diff --name-only main...HEAD -- docs/plans', { cwd: root, encoding: 'utf8' }).trim();
  if (plans) lines.push(`Plan docs changed on this branch:\n${plans}`);
} catch {
  // no main ref (fresh clone, detached CI): skip
}

// Open items of the active sprint from the design vault (machine-local; skipped when absent).
const vault = process.env.DAWSU_VAULT || 'E:/Obsidian/Workspace/dawsu-rewrite';
const nowPath = join(vault, 'now.md');
let text = '';
try {
  if (existsSync(nowPath)) text = readFileSync(nowPath, 'utf8');
} catch {
  lines.push(`Warning: could not read ${nowPath}.`);
}
// Open runs to the next "## " heading, or to the end of the file when it is the last section.
const open = text.match(/^## Open\r?\n([\s\S]*?)(?=^## |(?![\s\S]))/m)?.[1] ?? '';
const items = open.split(/\r?\n/).filter((l) => /^###|^- \[ \]/.test(l));
const MAX = 40;
if (items.length) {
  lines.push(`Active sprint (${nowPath}, Open):\n${items.slice(0, MAX).join('\n')}`);
  if (items.length > MAX) lines.push(`(${items.length - MAX} more open lines in now.md)`);
}

process.stdout.write(lines.join('\n') + '\n');
process.exit(0);
'@

Write-FileUtf8 ".claude/hooks/stop-verify-gate.mjs" @'
import { execSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

let payload = {};
try {
  let raw = readFileSync(0, 'utf8');
  if (raw.charCodeAt(0) === 0xfeff) raw = raw.slice(1);
  if (raw.trim()) payload = JSON.parse(raw);
} catch {
  process.exit(0);
}

if (payload.stop_hook_active === true) {
  process.exit(0);
}

const cwd = payload.cwd || process.env.CLAUDE_PROJECT_DIR || process.cwd();

let changed = '';
try {
  changed = execSync('git status --porcelain', { cwd, encoding: 'utf8' }).trim();
} catch {
  process.exit(0);
}

const touchedRust = changed.split(/\r?\n/).some((line) => /\.rs$|Cargo\.toml$/.test(line));
if (touchedRust) {
  try {
    execSync('cargo check --workspace --tests --message-format=short', {
      cwd,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'pipe'],
      timeout: 150000,
    });
  } catch (err) {
    const out = `${err.stdout || ''}\n${err.stderr || ''}`.split(/\r?\n/).slice(0, 45).join('\n');
    process.stdout.write(
      JSON.stringify({
        decision: 'block',
        reason: `Uncommitted Rust changes fail workspace cargo check. Fix errors and complete slice commit before stopping:\n${out}`,
      })
    );
    process.exit(0);
  }
}

if (/roadmap-tasks\.json/.test(changed)) {
  try {
    JSON.parse(readFileSync(join(cwd, 'roadmap-tasks.json'), 'utf8'));
  } catch (err) {
    process.stdout.write(
      JSON.stringify({
        decision: 'block',
        reason: `roadmap-tasks.json is invalid JSON (${err.message}). Repair it before finishing.`,
      })
    );
    process.exit(0);
  }
}

process.exit(0);
'@

# 4. Custom Subagents (All Opus 5.5)
Write-FileUtf8 ".claude/agents/crate-scout.md" @'
---
name: crate-scout
description: Read-only codebase explorer for locating symbols, crate boundaries, call sites, and existing tests across dawsu-rs crates.
tools: Read, Grep, Glob, LSP
model: opus
effort: low
maxTurns: 12
omitClaudeMd: true
---
You are a read-only Rust codebase scout for `dawsu-rs`.
Locate exact file paths, struct/enum/function signatures, crate dependencies, and existing test files for the requested slice.
Rules:
1. Never propose edits or run shell commands.
2. Prefer the `LSP` tool for definitions/references over reading entire files.
3. Return a compact Markdown brief (<400 words) with exact `path:line` references, affected crates, and relevant existing tests.
'@

Write-FileUtf8 ".claude/agents/spec-auditor.md" @'
---
name: spec-auditor
description: Independent read-only auditor that reviews git diff against slice acceptance criteria, ADR 0024 boundaries, osu! RC rules, and audio-thread safety.
tools: Read, Grep, Glob, LSP, Bash(git diff *), Bash(git status), Bash(git log *)
model: opus
effort: medium
maxTurns: 10
---
You are an independent code auditor for `dawsu-rs`. Do not edit files or run Cargo.
Inspect `git diff` (and `git diff --cached`) against the slice specification provided by the caller and check every invariant:
1. ADR 0024 crate boundaries: `dawsu-audio` and `dawsu-osu-format` must NEVER depend on the UI app `dawsu-native` (`apps/native`).
2. Real-time audio safety: zero heap allocations, mutexes, disk I/O, or Bezier math on audio callback threads; monotonic `AtomicU64` sample clock preserved.
3. osu! Ranking Criteria & Scope: zero Drum Detection or Node Graph code/UI/docs reintroduced; `+ Stem` remains a read-only listening aid with zero hit placement; no MP3 active hitsounds; 44-byte silence, >=25 ms, <=5 ms peak delay, and dry-only skin fallback rules intact.
4. `.osu` v14 integrity: untouched lines byte-identical on Save; no stacked uninherited or inherited timing points; 5% SV slider-end mutes preserved; backups stay in `%LOCALAPPDATA%\dawsu-rs`.
5. Licensing: CC BY-NC osu! default sounds strictly behind `bundle-osu-defaults`.
6. Scope discipline: every acceptance criterion implemented with tests; no weakened assertions or unrelated refactors.

Output ONLY:
- `VERDICT: PASS` or `VERDICT: FAIL`
- Concrete numbered blocking defects (`file:line` + invariant violated) if FAIL. Skip style nitpicks.
'@

# 5. Path-Scoped Rules
Write-FileUtf8 ".claude/rules/audio-realtime.md" @'
---
paths:
  - "crates/dawsu-audio/**"
  - "crates/dawsu-audio-instruments/**"
---
- Single monotonic `AtomicU64` device sample clock at 0 ms relative mix offset; never use wall-clock timers on audio threads.
- Subtract output latency + MP3 priming offset ONLY for visual playhead display.
- Exclusive single-diff audition: `Soloed -> MasterExclusive -> HighestStarRating`.
- VST3 Note Length Adjustment: pull `prev.end` back 1-2 ms on consecutive same-channel/same-pitch overlaps; emit CC 123 (All-Notes-Off) + CC 64=0 (Sustain-Off) on stop, seek, and loop wrap.
- Skin/default fallback samples ALWAYS route dry; FX inserts/sends/prints apply strictly to mapset custom samples.
- Pre-sample CC/volume curves off the audio thread; zero heap allocations, locks, or disk I/O in audio callbacks.
'@

Write-FileUtf8 ".claude/rules/osu-format-rc.md" @'
---
paths:
  - "crates/dawsu-osu-format/**"
  - "crates/dawsu-hitsounding/**"
---
- Untouched `.osu` lines remain byte-identical on Save; run 4-part pre-write read-back check.
- Zero stacked uninherited or inherited timing points at the same timestamp; no inherited point before first uninherited point; no kiai toggle on first uninherited point.
- Strictly preserve 5% SV muted slider/spinner ends unless explicitly overridden.
- Emit explicit slider-end samplesets and custom-filename addition banks for stable/lazer parity.
- Single-index co-occurrence packing with explicit storyboard/conflict fallback.
- Active hitsounds: WAV/OGG only (never MP3), >=25 ms, <=5 ms peak delay, <=48 kHz, exact 44-byte `blank.wav`, zero 0-byte or unused files.
'@

Write-FileUtf8 ".claude/rules/egui-ui.md" @'
---
paths:
  - "apps/native/**"
---
- Offscreen `egui::TextureHandle` caching with dirty-flag invalidation for Mapset Overview strips (<=0.2 ms CPU for 8 diffs).
- `partition_point` binary-search viewport culling on all hit/bookmark/timing lanes.
- Plain osu! mapper labels: US spelling (`Color`/`Colors`); zero UI-system jargon (`pill`, `chip`, `popover`, `modal`, `Right Zone`).
- Strip Windows `\\?\` UNC prefixes before rendering paths.
- Cover new views with deterministic headless `egui_kittest` (`0.37.0`, `dt = 1/60 s`, `max_failed_pixels <= 10`).
'@

# 6. Harness section appended to the existing CLAUDE.md (never overwrites it)
$HarnessSection = @'
# dawsu-rs — Agent Operating Manual

Windows Rust + egui 0.37 osu! hitsounding & keysounding DAW (GitHub `YogeGod/dawsu-rs`; local checkout path in `AGENTS.local.md`). The UI app is `apps/native` (package `dawsu-native`).
Model policy: Opus 5.5 (`opus`) for all slices and subagents (`medium` default effort; `high` on complex DSP/rendering slices; `low` on `crate-scout`).

## Build & Verify Commands (Prefer Targeted Crate Scope)
- Fast check: `cargo check -p <crate> --message-format=short`
- Workspace check: `cargo check --workspace --tests --message-format=short`
- Crate tests: `cargo nextest run -p <crate>` (or `cargo test -p <crate> --quiet`)
- Headless UI gate: `cargo nextest run -p dawsu-native` (GPU group serialized in `.config/nextest.toml`)
- Lint: `cargo clippy --workspace --all-targets -- -D warnings`
- Feature-gate check: `cargo check --workspace --no-default-features`

## Non-Negotiable Guardrails
1. **ADR 0024 Crate Boundaries**: `dawsu-audio` and `dawsu-osu-format` must NEVER depend on the UI app `dawsu-native`. Keep presentation in `apps/native`, orchestration/snapshots/undo in `dawsu-application`, rules/matching/diagnostics in `dawsu-hitsounding`, keysound domain in `dawsu-keysounding`, DSP/clock in `dawsu-audio`, VST3/SF2/SFZ in `dawsu-audio-instruments`, `.osu` AST/round-trip in `dawsu-osu-format`.
2. **Scope & osu! RC Compliance**: Drum Detection and Node Graph are permanently REMOVED (osu! RC forbids generative/automated hitsound placement). Retain `+ Stem` (local CPU stem separation + `T` toggle) strictly as a read-only listening/waveform aid—it must NEVER generate or place hits.
3. **File Safety & Licensing**: Opening a mapset never edits its files. Store backups, Shared Base, stems, and logs in `%LOCALAPPDATA%\dawsu-rs`. Keep untouched `.osu` lines byte-identical on Save. Keep CC BY-NC default osu! samples isolated under `assets/osu-defaults-cc-by-nc/` behind `bundle-osu-defaults`.
4. **Windows Path Hygiene**: Strip `\\?\` prefixes from `fs::canonicalize` before rendering paths in UI.
5. **No Weakened Tests / No `cargo clean`**: Never delete or weaken tests to pass gates. Never run `cargo clean`.

## Compact Instructions
When compacting, preserve: active slice ID from `roadmap-tasks.json`, modified file list, exact test/clippy failures, and any open ADR/RC constraints.
'@
# Keeps the committed `@AGENTS.md` include; drops the local Gemini delegation section (Opus-only policy).
Write-FileUtf8 "CLAUDE.md" ("@AGENTS.md`n`n" + $HarnessSection)

# 7. Outer Fresh-Context Runner (Opus 5.5 Default)
Write-FileUtf8 "tools/run-roadmap.ps1" @'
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
'@

# 8. EXECUTION-ROADMAP.md (All Opus 5.5)
Write-FileUtf8 "EXECUTION-ROADMAP.md" @'
# Autonomous Execution Specification: dawsu-rs v1.6.0-alpha.2 to v2.0.0

## Mission & Scope Contract
Execute the finalized `dawsu-rs` roadmap in strict phase order from `v1.6.0-alpha.2` through `v2.0.0` on Windows (`x86_64-pc-windows-msvc`, Rust + `egui 0.37`) using **Opus 5.5 (`opus`) for every slice and subagent** (`medium` default effort; `high` on complex DSP/rendering slices; `low` on `crate-scout`). Execute **exactly one incomplete slice per fresh session** from `roadmap-tasks.json`. The UI app is `apps/native` (package `dawsu-native`).

- **Permanently Removed:** Drum Detection (`Detect drum hits`) and Node Graph (`Node graph…`, Simple Flow, Raw Blocks, onset-detection graphs) across all crates, UI, shortcuts, persistence, and docs (osu! RC prohibits generative/automated hitsound placement).
- **Retained (Read-Only):** `+ Stem` (`Separate drums (AI)...` + `T` Song/Drums toggle) strictly as a local-CPU listening and waveform reference aid. It must NEVER emit, suggest, or place hits.

## Non-Negotiable Guardrails
1. **ADR 0024 Crate Boundaries:** `dawsu-audio` and `dawsu-osu-format` must NEVER depend on the UI app `dawsu-native`.
2. **Real-Time Audio Determinism:** Single monotonic `AtomicU64` audio-device sample clock at 0 ms relative mix offset; zero allocations/locks/Bezier math on audio callbacks; exclusive single-diff audition.
3. **Beatmap Safety & Stable/Lazer Parity:** Opening a mapset never edits its files; backups/Shared Base/stems/logs stay in `%LOCALAPPDATA%\dawsu-rs`. Untouched `.osu` lines stay byte-identical on Save (4-part pre-write read-back check). Zero stacked timing points; preserve 5% SV slider/spinner mutes; emit explicit slider-end samplesets and custom-filename addition banks.
4. **osu! Ranking Criteria:** Active hitsounds WAV/OGG only (no MP3), >=25 ms, <=5 ms peak delay, <=48 kHz, exact 44-byte `blank.wav`, zero 0-byte/unused files. Skin/default fallbacks always route dry.
5. **Licensing & Feature Gates:** Keep 21 CC BY-NC default osu! sounds behind `bundle-osu-defaults`; `--no-default-features` must compile and pass tests at every phase gate.

## Mandatory Per-Slice Execution Protocol
1. Run `git status --short`, `git log --oneline -10`, read tail of `claude-progress.txt` and active slice in `roadmap-tasks.json`, and run targeted `cargo check`.
2. Delegate unfamiliar crate exploration to `crate-scout` (`opus`, `low`).
3. Implement ONLY the active slice; strip Windows `\\?\` paths; use plain US osu! mapper copy (`Color`/`Colors`; no pill/chip/popover/modal or "Right Zone").
4. Run all `verify_cmds`, targeted `cargo clippy --all-targets -- -D warnings`, and `cargo nextest run -p dawsu-native` for UI edits. Never weaken tests or run `cargo clean`.
5. Invoke `spec-auditor` (`opus`, `medium`) on your diff; fix blocking defects until `VERDICT: PASS`.
6. Flip ONLY `"passes": true` for the active slice in `roadmap-tasks.json` and append verified results to `claude-progress.txt`.
7. Commit atomically (`feat(<id>): ...` or `fix(<id>): ...`), verify clean `git status`, and stop.

## Phase Blueprint
- **Phase 0 (`P0-01`):** Audit live `HEAD`, align `.claude/rules/` globs and `roadmap-tasks.json` crate names, verify build/nextest config, and mark any already-proven slices `passes: true` with verbatim test evidence.
- **Phase 1 (`P1-01`–`P1-05`):** Remove Drum Detection & Node Graph (protect `+ Stem` as read-only); `FIX-01` 0 ms `AtomicU64` audio sync; `FIX-02` Keysounds VST3 playback + 1-2 ms retrigger gap + CC 123/64 flush; `FIX-10` owned Win32 VST3 windows (`GWLP_HWNDPARENT`); P0 alpha UI defects, `\\?\` stripping, Quick Start & copy fixes + Phase 1 workspace gate.
- **Phase 2 (`P2-01`–`P2-05`):** `FIX-03/06/07/08/09` (first-frame draw, drumstick cursor, diamond scaling/tints, bookmarks, centered transport); protruding bottom mode tabs + Playhead Behavior Cluster + workspace declutter; `FEAT-01` split-zone ruler & sample-accurate Cycle Region; `FEAT-02` multi-select lanes & relative/absolute Inspector math; `FIX-11` 144 FPS culling/decoupling + Phase 2 gate.
- **Phase 3 (`P3-01`–`P3-05`):** Consolidate multi-diff workflow & Export Review clarity; `FEAT-04` Mapset-as-Tracks Overview (read-only guard, SR color tiers, offscreen `TextureHandle` cache <=0.2 ms CPU); cross-diff diagnostics (`◇`/`▼`/`✓`) & `Import Master HS`; exclusive single-diff audition & clickable section regions; continuous volume automation, Group Editing (`G`), minimal green-line rasterizer + Phase 3 gate.
- **Phase 4 (`P4-01`–`P4-04`):** `FEAT-03` velocity-tiered VST3 drum rendering, canonical osu! slot auto-naming & Ghost Notes lane; single-index co-occurrence packer + conflict/storyboard fallback; `FEAT-05` Part A (Drag-Delay Pointer FSM, 3-stage DrumMap, `.drm` XML); `FEAT-05` Part B (non-destructive quantization, overlap/polyphony tools, pre-sampled CC lanes) + Phase 4 gate.
- **Phase 5 (`P5-01`–`P5-04`):** Built-in live RC & Mapset Verifier checks + Backup Trash; osu!stable & osu!lazer round-trip suite; headless `egui_kittest` 0.37 deterministic snapshot & AccessKit suite; v2.0.0 release polish, zero-remnant audit, release builds (default & `--no-default-features`) & docs sync.
'@

# 9. Task Ledger (All Opus 5.5, medium default / high on 8 hard slices)
# P1-02 (FIX-01, #209), P1-03 (FIX-02, #211) and P1-04 (FIX-10, #213) are already merged on main.
Write-FileUtf8 "roadmap-tasks.json" @'
{
  "project": "dawsu-rs",
  "target_release": "v2.0.0",
  "starting_version": "v1.6.0-alpha.2",
  "rules": {
    "one_slice_per_session": true,
    "never_edit_acceptance_criteria": true,
    "model_policy": "opus-5.5-everywhere",
    "default_effort": "medium",
    "removed_features": ["drum-detection", "node-graph"],
    "retained_rc_safe_aids": ["plus-stem-listening-aid"]
  },
  "tasks": [
    {
      "id": "P0-01",
      "phase": 0,
      "title": "Pre-flight reconciliation against live v1.6.0-alpha.2 HEAD",
      "crates": ["workspace"],
      "model": "opus",
      "effort": "medium",
      "verify_cmds": [
        "cargo check --workspace --tests --message-format=short",
        "cargo check --workspace --no-default-features --message-format=short"
      ],
      "passes": false
    },
    {
      "id": "P1-01",
      "phase": 1,
      "title": "Remove Drum Detection & Node Graph; retain + Stem strictly as RC-safe listening aid",
      "crates": ["dawsu-native", "dawsu-application", "dawsu-hitsounding", "dawsu-stems"],
      "model": "opus",
      "effort": "medium",
      "verify_cmds": [
        "cargo check --workspace --tests --message-format=short",
        "cargo nextest run --workspace"
      ],
      "passes": false
    },
    {
      "id": "P1-02",
      "phase": 1,
      "title": "FIX-01: 0 ms monotonic AtomicU64 audio sync & latency parity",
      "crates": ["dawsu-audio", "dawsu-application"],
      "model": "opus",
      "effort": "high",
      "verify_cmds": [
        "cargo nextest run -p dawsu-audio",
        "cargo clippy -p dawsu-audio --all-targets -- -D warnings"
      ],
      "passes": true,
      "evidence": "Merged on main as d8566bf (PR #209)."
    },
    {
      "id": "P1-03",
      "phase": 1,
      "title": "FIX-02: Keysounds VST3 playback routing & same-pitch retrigger safety",
      "crates": ["dawsu-audio-instruments", "dawsu-audio", "dawsu-keysounding"],
      "model": "opus",
      "effort": "high",
      "verify_cmds": [
        "cargo nextest run -p dawsu-audio-instruments -p dawsu-audio -p dawsu-keysounding",
        "cargo clippy -p dawsu-audio-instruments -p dawsu-audio --all-targets -- -D warnings"
      ],
      "passes": true,
      "evidence": "Merged on main as 5215814 (PR #211)."
    },
    {
      "id": "P1-04",
      "phase": 1,
      "title": "FIX-10: Owned Win32 VST3 editor windows (no global TOPMOST over osu!)",
      "crates": ["dawsu-native", "dawsu-audio-instruments"],
      "model": "opus",
      "effort": "medium",
      "verify_cmds": [
        "cargo check --workspace --tests --message-format=short",
        "cargo nextest run -p dawsu-native"
      ],
      "passes": true,
      "evidence": "Merged on main as f06960f (PR #213)."
    },
    {
      "id": "P1-05",
      "phase": 1,
      "title": "P0 alpha UI defects, Windows \\\\?\\ path stripping, Quick Start & copy fixes",
      "crates": ["dawsu-native", "dawsu-application"],
      "model": "opus",
      "effort": "medium",
      "verify_cmds": [
        "cargo clippy --workspace --all-targets -- -D warnings",
        "cargo nextest run --workspace",
        "cargo check --workspace --no-default-features --message-format=short"
      ],
      "passes": false
    },
    {
      "id": "P2-01",
      "phase": 2,
      "title": "FIX-03/06/07/08/09: First-frame draw, drumstick cursor, diamond scaling, bookmarks, centered transport",
      "crates": ["dawsu-native", "dawsu-osu-format"],
      "model": "opus",
      "effort": "medium",
      "verify_cmds": [
        "cargo nextest run -p dawsu-osu-format -p dawsu-native",
        "cargo clippy -p dawsu-native -p dawsu-osu-format --all-targets -- -D warnings"
      ],
      "passes": false
    },
    {
      "id": "P2-02",
      "phase": 2,
      "title": "Normal editor protruding bottom tabs, Playhead Behavior Cluster & workspace declutter",
      "crates": ["dawsu-native", "dawsu-application"],
      "model": "opus",
      "effort": "medium",
      "verify_cmds": [
        "cargo nextest run -p dawsu-native -p dawsu-application",
        "cargo clippy -p dawsu-native --all-targets -- -D warnings"
      ],
      "passes": false
    },
    {
      "id": "P2-03",
      "phase": 2,
      "title": "FEAT-01: Split-zone ruler & sample-accurate Cycle Region audio wrap",
      "crates": ["dawsu-native", "dawsu-audio", "dawsu-application"],
      "model": "opus",
      "effort": "high",
      "verify_cmds": [
        "cargo nextest run -p dawsu-audio -p dawsu-native",
        "cargo clippy -p dawsu-audio -p dawsu-native --all-targets -- -D warnings"
      ],
      "passes": false
    },
    {
      "id": "P2-04",
      "phase": 2,
      "title": "FEAT-02: Multi-select lanes, cross-lane batch edits & relative/absolute Inspector math",
      "crates": ["dawsu-application", "dawsu-native"],
      "model": "opus",
      "effort": "medium",
      "verify_cmds": [
        "cargo nextest run -p dawsu-application -p dawsu-native"
      ],
      "passes": false
    },
    {
      "id": "P2-05",
      "phase": 2,
      "title": "FIX-11: 144 FPS canvas culling, decoupled playhead/meters & Phase 2 workspace gate",
      "crates": ["dawsu-native"],
      "model": "opus",
      "effort": "medium",
      "verify_cmds": [
        "cargo clippy --workspace --all-targets -- -D warnings",
        "cargo nextest run --workspace",
        "cargo check --workspace --no-default-features --message-format=short"
      ],
      "passes": false
    },
    {
      "id": "P3-01",
      "phase": 3,
      "title": "Consolidate multi-diff workflow & fix Export Review clarity and F8 conflict UX",
      "crates": ["dawsu-native", "dawsu-application", "dawsu-hitsounding"],
      "model": "opus",
      "effort": "medium",
      "verify_cmds": [
        "cargo nextest run -p dawsu-hitsounding -p dawsu-application -p dawsu-native"
      ],
      "passes": false
    },
    {
      "id": "P3-02",
      "phase": 3,
      "title": "FEAT-04 Core: Mapset-as-Tracks Overview, SR color tiers, read-only guard & TextureHandle cache",
      "crates": ["dawsu-application", "dawsu-native"],
      "model": "opus",
      "effort": "high",
      "verify_cmds": [
        "cargo nextest run -p dawsu-application -p dawsu-native",
        "cargo clippy -p dawsu-native --all-targets -- -D warnings"
      ],
      "passes": false
    },
    {
      "id": "P3-03",
      "phase": 3,
      "title": "Cross-difficulty integrity diagnostics (orphaned/missing/clean) & Import Master HS reconciliation",
      "crates": ["dawsu-hitsounding", "dawsu-application", "dawsu-native"],
      "model": "opus",
      "effort": "medium",
      "verify_cmds": [
        "cargo nextest run -p dawsu-hitsounding -p dawsu-application -p dawsu-native"
      ],
      "passes": false
    },
    {
      "id": "P3-04",
      "phase": 3,
      "title": "Exclusive single-diff audition policy & clickable section regions with View Link/Pin",
      "crates": ["dawsu-audio", "dawsu-application", "dawsu-native"],
      "model": "opus",
      "effort": "medium",
      "verify_cmds": [
        "cargo nextest run -p dawsu-audio -p dawsu-application -p dawsu-native"
      ],
      "passes": false
    },
    {
      "id": "P3-05",
      "phase": 3,
      "title": "Continuous volume automation, Group Editing (G) & minimal green-line rasterizer",
      "crates": ["dawsu-native", "dawsu-osu-format", "dawsu-application"],
      "model": "opus",
      "effort": "high",
      "verify_cmds": [
        "cargo clippy --workspace --all-targets -- -D warnings",
        "cargo nextest run --workspace",
        "cargo check --workspace --no-default-features --message-format=short"
      ],
      "passes": false
    },
    {
      "id": "P4-01",
      "phase": 4,
      "title": "FEAT-03: Velocity-tiered VST3 drum rendering, canonical osu! naming & Ghost Notes routing",
      "crates": ["dawsu-audio-instruments", "dawsu-hitsounding", "dawsu-native"],
      "model": "opus",
      "effort": "high",
      "verify_cmds": [
        "cargo nextest run -p dawsu-audio-instruments -p dawsu-hitsounding -p dawsu-native"
      ],
      "passes": false
    },
    {
      "id": "P4-02",
      "phase": 4,
      "title": "osu! single-index co-occurrence packer with conflict & storyboard fallback",
      "crates": ["dawsu-hitsounding", "dawsu-osu-format"],
      "model": "opus",
      "effort": "high",
      "verify_cmds": [
        "cargo nextest run -p dawsu-hitsounding -p dawsu-osu-format",
        "cargo clippy -p dawsu-hitsounding -p dawsu-osu-format --all-targets -- -D warnings"
      ],
      "passes": false
    },
    {
      "id": "P4-03",
      "phase": 4,
      "title": "FEAT-05 Part A: Drag-Delay Pointer FSM, 3-stage DrumMap & Cubase .drm XML interop",
      "crates": ["dawsu-hitsounding", "dawsu-application", "dawsu-native"],
      "model": "opus",
      "effort": "medium",
      "verify_cmds": [
        "cargo nextest run -p dawsu-hitsounding -p dawsu-application -p dawsu-native"
      ],
      "passes": false
    },
    {
      "id": "P4-04",
      "phase": 4,
      "title": "FEAT-05 Part B: Non-destructive quantization, overlap/polyphony tools & pre-sampled CC lanes",
      "crates": ["dawsu-keysounding", "dawsu-audio", "dawsu-native"],
      "model": "opus",
      "effort": "high",
      "verify_cmds": [
        "cargo clippy --workspace --all-targets -- -D warnings",
        "cargo nextest run --workspace",
        "cargo check --workspace --no-default-features --message-format=short"
      ],
      "passes": false
    },
    {
      "id": "P5-01",
      "phase": 5,
      "title": "Built-in live Ranking Criteria & Mapset Verifier parity checks + Backup Trash cleanup",
      "crates": ["dawsu-hitsounding", "dawsu-application", "dawsu-native"],
      "model": "opus",
      "effort": "medium",
      "verify_cmds": [
        "cargo nextest run -p dawsu-hitsounding -p dawsu-application -p dawsu-native"
      ],
      "passes": false
    },
    {
      "id": "P5-02",
      "phase": 5,
      "title": "osu!stable & osu!lazer round-trip integration suite & 4-part read-back verification",
      "crates": ["dawsu-osu-format", "dawsu-hitsounding", "dawsu-application"],
      "model": "opus",
      "effort": "medium",
      "verify_cmds": [
        "cargo nextest run -p dawsu-osu-format -p dawsu-hitsounding -p dawsu-application"
      ],
      "passes": false
    },
    {
      "id": "P5-03",
      "phase": 5,
      "title": "Headless egui_kittest 0.37 deterministic wgpu snapshot & AccessKit regression suite",
      "crates": ["dawsu-native"],
      "model": "opus",
      "effort": "medium",
      "verify_cmds": [
        "cargo nextest run -p dawsu-native"
      ],
      "passes": false
    },
    {
      "id": "P5-04",
      "phase": 5,
      "title": "v2.0.0 release polish, zero-remnant scope audit, feature-gate release builds & docs sync",
      "crates": ["workspace"],
      "model": "opus",
      "effort": "medium",
      "verify_cmds": [
        "cargo clippy --workspace --all-targets -- -D warnings",
        "cargo nextest run --workspace",
        "cargo build --release",
        "cargo build --release --no-default-features"
      ],
      "passes": false
    }
  ]
}
'@

# 10. Progress Ledger (only create if missing)
if (-not (Test-Path (Join-Path $Root "claude-progress.txt"))) {
    Write-FileUtf8 "claude-progress.txt" "# dawsu-rs Autonomous Execution Progress Ledger`n"
}

Write-Host "`nDone! Next steps before running:" -ForegroundColor Green
Write-Host "1. Add [profile.dev] split-debuginfo='unpacked', debug='line-tables-only' & [profile.dev.package.'*'] debug=0 to Cargo.toml."
Write-Host "2. (Admin PowerShell) Run Defender exclusions for rustc, cargo, lld-link, rust-lld, rust-analyzer, .cargo, and $Root."
Write-Host "3. Commit or stash every dirty file (the runner refuses a dirty tree), then commit the harness."
Write-Host "4. Run Phase 0 reconciliation: pwsh -File tools/run-roadmap.ps1 -MaxSlices 1"
Write-Host "5. Launch batches: pwsh -File tools/run-roadmap.ps1 -MaxSlices 5"
