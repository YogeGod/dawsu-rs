// Shortens the output of plain cargo commands and blocks commands that wipe the build folder.
// settings.json starts it only for commands that run cargo or contain one of those two texts: starting
// Node takes 30 ms, 180 ms on a busy PC, and 95 of 100 shell commands need nothing from it. The deny list
// there stops `git push --force` and `git push -f`, written like that; a flag after the branch name was
// never caught. A new text to block below needs its own "if" line in settings.json.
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