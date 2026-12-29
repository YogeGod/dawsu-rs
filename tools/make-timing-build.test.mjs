import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";

const skip = process.platform !== "win32" || spawnSync("pwsh", ["-NoProfile", "-Command", "exit 0"]).status !== 0;
const marker = "MZ\0DAWSU_TEST_HELPER_MARKER";
const exe = "dawsu-timing.exe";

function fixture(t, bytes = marker) {
  const dir = mkdtempSync(join(tmpdir(), "timing build "));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const data = join(dir, "data");
  const out = join(dir, "out");
  const target = join(dir, "target");
  const counter = join(data, "build-number.txt");
  const calls = join(dir, "calls");
  mkdirSync(data);
  writeFileSync(counter, "41");
  mkdirSync(join(target, "testbuild"), { recursive: true });
  writeFileSync(join(target, "testbuild", exe), bytes);
  const cargo = join(dir, "cargo.cmd");
  writeFileSync(cargo, '@echo %DAWSU_TEST_BUILD_NUMBER% %DAWSU_BUILD_COMMIT% %DAWSU_TEST_BUILD_TIME% %*>>"%~dp0calls"\r\n@exit /b 0\r\n');
  function run(options = "-OutDir $env:TEST_OUT", setup = "") {
    const result = spawnSync("pwsh", ["-NoProfile", "-Command",
      `${setup} & ./tools/make-test-build.ps1 -TimingOnly -DataDir $env:TEST_DATA -TargetDir $env:TEST_TARGET -Cargo $env:TEST_CARGO ${options}`],
    { cwd: join(import.meta.dirname, ".."), encoding: "utf8",
      env: { ...process.env, TEST_DATA: data, TEST_OUT: out, TEST_TARGET: target, TEST_CARGO: cargo, DAWSU_DEV_CACHE: dir } });
    return { status: result.status, output: result.stdout + result.stderr };
  }
  return { data, out, target, counter, calls, run };
}

test("TimingOnly publishes just the marked timing app with the shared number and build identity", { skip }, t => {
  const { data, out, target, counter, calls, run } = fixture(t);
  const { status, output } = run();
  assert.equal(status, 0, output);
  const call = readFileSync(calls, "utf8").trim().replaceAll('"', "");
  const [, id, time, args] = call.match(/^42 ([a-f0-9]+(?:-dirty)?) (\d{4}-\d\d-\d\d \d\d:\d\d:\d\d [+-]\d\d:\d\d) (.*)$/);
  assert.equal(args, `build -p dawsu-timing-app --bin dawsu-timing --profile testbuild --locked --target-dir ${target}`);
  assert.match(output, /dawsu! Timing TEST #42/);
  const manifest = readFileSync(new URL("../Cargo.toml", import.meta.url), "utf8");
  const version = manifest.match(/^version\s*=\s*"([^"]+)"/m)[1];
  for (const value of [version, id, time, join(out, exe)]) assert.ok(output.includes(value), output);
  assert.deepEqual(readdirSync(out), [exe]);
  assert.equal(readFileSync(join(out, exe), "utf8"), marker);
  assert.deepEqual(readdirSync(data), ["build-number.txt"]);
  assert.equal(readFileSync(counter, "utf8"), "42");
  const duplicate = run();
  assert.notEqual(duplicate.status, 0);
  assert.match(duplicate.output, /new or empty output folder/);
  assert.equal(readFileSync(calls, "utf8").trim().split(/\r?\n/).length, 1);
});

test("TimingOnly refuses unmarked output before publishing or consuming a number", { skip }, t => {
  const { run, out, counter } = fixture(t, "release");
  const result = run();
  assert.notEqual(result.status, 0);
  assert.match(result.output, /no test-build marker/);
  assert.equal(existsSync(out), false);
  assert.equal(readFileSync(counter, "utf8"), "41");
});

test("TimingOnly rejects conflicting switches, implicit output and a running app before cargo", { skip }, t => {
  const { run, calls, out } = fixture(t);
  mkdirSync(out);
  for (const options of ["", "-OutDir $env:TEST_OUT -ChecklistOnly", "-OutDir $env:TEST_OUT -Features demo"]) {
    const result = run(options);
    assert.notEqual(result.status, 0);
    assert.match(result.output, /TimingOnly/);
  }
  const running = run(undefined, `function Get-Process { if ($args -contains 'dawsu-timing') {
    [pscustomobject]@{ Path = Join-Path $env:TEST_OUT 'dawsu-timing.exe'; Name = 'dawsu-timing'; Id = 123 }
  } };`);
  assert.match(running.output, /Close the test build first/);
  assert.equal(existsSync(calls), false);
});
