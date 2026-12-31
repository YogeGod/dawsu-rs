#!/usr/bin/env node
// One-command handoff verifier for dawsu-rs.
//
// Usage: node tools/verify-handoff.mjs [--auto] [--ui-only] [--with-everyday] [--nextest | --no-nextest] [--help]
//
// Checks (the editor is the native egui app, apps/gui, since the W5-3 cutover):
//   1. Git working tree cleanliness (warns if dirty)
//   1b. cargo fmt --all -- --check (also runs under --auto when no Rust file changed; skipped with --ui-only)
//   2. cargo clippy --workspace --all-targets --locked -- -D warnings
//   3. cargo nextest run --workspace --locked --no-fail-fast (auto-detected; falls back to cargo test or --no-nextest)
//   4. cargo build -p dawsu-native --profile test --locked (the editor binary)
//   4b. cargo check --workspace --no-default-features --locked, and
//       cargo check -p dawsu-native --no-default-features --locked (the editor without osu!'s
//       CC BY-NC default sounds; the workspace check alone still gets them through ui-workbench)
//   4d. cargo clippy of dawsu-native and dawsu-test-helper with --features dawsu-native/test-helper,
//       and the helper's own tests in dawsu-native with it (the GUI Test Helper, test builds only;
//       the steps above never build it)
//      Steps 2-4d are skipped with --ui-only, or with --auto when no Rust/Cargo file changed.
//      With --auto and changes confined to workspace packages, the slow steps shrink to what the change
//      can break: step 3 tests the changed crates, every crate that uses them, and dawsu-test-support
//      (its tests scan the whole workspace); step 4 is left out (Clippy and 4b already type-check the
//      editor); the 4d tests run only when helper code changed. GitHub's checks.yml always runs every
//      step in full, and so does this script without --auto (use that for a release).
//      dawsu-test-support runs first, on its own: it takes seconds and finds files over the size cap.
//      When the format check, Clippy or those structure tests fail, --auto leaves out the steps after
//      it: the fix changes the code, so they would have to run again anyway.
//      A green run on a clean tree is noted in the shared .git folder. The next --auto run on a later
//      commit of the branch checks only what changed since then.
//   4c. node --test tests/tools/verify-handoff.test.mjs and node --test tests/tools/mv-oracle/oracle.test.mjs
//       (they run next to the cargo steps)
//       (skipped with --ui-only only: the first file runs this script with --ui-only)
//   5. --with-everyday: reports SKIP (headless UI smoke runs via egui_kittest inside cargo test;
//      real OS window/audio/picker flows use the manual checklist on a copied map).
//   6. git diff --stat origin/main...HEAD with risk flags for Cargo.toml / Cargo.lock edits
//      and an informational reminder when crates/ count changes.

import { spawn, spawnSync } from "node:child_process";
import { appendFileSync, closeSync, existsSync, mkdtempSync, openSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "..");

// Embedded by a dawsu-test-helper test, although it sits outside every crate.
const MOCKUP_TEMPLATE = "tools/test-helper/mockup-template.html";

// The structure tests in dawsu-test-support scan the files that make a release.
function isReleaseFile(path) {
  return /^(?:tools\/package-[^/]+\.(?:ps1|sh)|installer\/.+|\.github\/workflows\/(?:release|checks)\.yml)$/.test(path);
}

export function isRustAffectingPath(filePath) {
  const normalized = String(filePath ?? "")
    .replaceAll("\\", "/")
    .replace(/^(?:\.\/)+/, "");
  if (!normalized) return false;
  if (normalized.endsWith(".rs")) return true;
  if (/(?:^|\/)(?:Cargo\.toml|Cargo\.lock|rust-toolchain\.toml|\.?clippy\.toml)$/.test(normalized)) return true;
  if (normalized.startsWith(".cargo/")) return true;
  if (
    // Tests read or embed all kinds of files here: icons, sounds, CSV cases, the VST3 host source.
    (/^(?:crates|apps|native|tests\/(?:apps|crates|native|ui-workbench))\//.test(normalized) && !normalized.endsWith(".md")) ||
    normalized.startsWith("tests/crates/dawsu-test-helper/fixtures/run-logs/") ||
    normalized === MOCKUP_TEMPLATE ||
    normalized.startsWith("assets/osu-defaults-cc-by-nc/") ||
    isReleaseFile(normalized) ||
    normalized === "tools/semver-pe.ps1"
  ) {
    return true;
  }
  return normalized.startsWith("tests/fixtures/") && !normalized.endsWith(".md");
}

// The builds without default features (step 4b). The workspace check alone is not enough: tests/ui-workbench
// turns on dawsu-application's defaults, so only the dawsu-native check compiles the editor without
// osu!'s CC BY-NC default sounds (assets/osu-defaults-cc-by-nc/).
export const FEATURE_OFF_CHECKS = [
  {
    label: "Feature-off check (cargo check --workspace --no-default-features --locked)",
    args: ["check", "--workspace", "--no-default-features", "--locked"],
  },
  {
    label: "Editor without osu! default sounds (cargo check -p dawsu-native --no-default-features --locked)",
    args: ["check", "-p", "dawsu-native", "--no-default-features", "--locked"],
  },
];

// The GUI Test Helper checks (step 4d). The helper is built only with `--features test-helper`
// (test builds), so the workspace Clippy and tests above never see its code. Plan
// 2026-12-11-gui-test-helper, 3.9 item 6. checks.yml runs the `cargo nextest run` form.
export function featureOnChecks({ nextest = false } = {}) {
  const scope = ["-p", "dawsu-native", "-p", "dawsu-test-helper", "--features", "dawsu-native/test-helper"];
  // With dawsu-application named too, Cargo picks the same features for it as in the workspace Clippy
  // and uses that result again instead of checking the biggest crate a second time.
  const clippy = ["clippy", "-p", "dawsu-application", ...scope, "--all-targets", "--locked", "--", "-D", "warnings"];
  // Only the helper's own tests ("helper" is in the name of each): the workspace tests above run the rest.
  const tests = [...(nextest ? ["nextest", "run"] : ["test"]), "-p", "dawsu-native", "--features", "dawsu-native/test-helper", "--locked", "--no-fail-fast", "helper"];
  return [
    { label: `GUI Test Helper lints (cargo ${clippy.join(" ")})`, args: clippy },
    { label: `GUI Test Helper tests (cargo ${tests.join(" ")})`, args: tests },
  ];
}

// The format check (step 1b). Cheap, so --auto runs it even when it skips the other Rust checks.
export const FMT_CHECK = {
  label: "Format check (cargo fmt --all -- --check)",
  args: ["fmt", "--all", "--", "--check"],
};

// The test profile: the tests just built the libraries that way, so only what differs is compiled.
const EDITOR_BUILD = {
  label: "Editor build (cargo build -p dawsu-native --profile test --locked)",
  args: ["build", "-p", "dawsu-native", "--profile", "test", "--locked"],
};

// The tool tests (step 4c), run with `node --test <file>` from the repo root.
export const NODE_TEST_FILES = ["tests/tools/verify-handoff.test.mjs", "tests/tools/mv-oracle/oracle.test.mjs"];

export function nodeTestLabel(file) {
  return `Node tests (node --test ${file})`;
}

// An empty change set means HEAD is the base itself (e.g. the full gate on main): check everything.
export function autoSkipsRustChecks(changedPaths) {
  return changedPaths.length > 0 && !changedPaths.some(isRustAffectingPath);
}

const packageDir = /^(?:(?:crates|apps)\/[^/]+|tests\/ui-workbench)(?=\/)/;
const packageTest = /^tests\/((?:crates|apps)\/[^/]+)\//;
const architectureTest = /^tests\/architecture\/[^/]+\.rs$/;

// Test code only: a change here cannot break another crate.
export function isTestOnlyPath(filePath) {
  const path = String(filePath).replaceAll("\\", "/");
  return path.endsWith(".rs") && (
    architectureTest.test(path) || packageTest.test(path) || path.startsWith("tests/ui-workbench/unit/")
  );
}

// The crates whose tests a change can break, or null for "test everything".
// packages: [{ name, dir, deps }], dir relative to the repo ("crates/dawsu-audio").
export function affectedPackages(changedPaths, packages) {
  const byDir = new Map(packages.map(pkg => [pkg.dir, pkg.name]));
  const affected = new Set();
  const addWithUsers = name => {
    const queue = [name];
    const seen = new Set(queue);
    while (queue.length > 0) {
      const current = queue.pop();
      affected.add(current);
      for (const pkg of packages) {
        if (pkg.deps.includes(current) && !seen.has(pkg.name)) {
          seen.add(pkg.name);
          queue.push(pkg.name);
        }
      }
    }
  };
  for (const changed of changedPaths) {
    const path = String(changed).replaceAll("\\", "/");
    // Embedded by dawsu-test-helper, which does not depend on the crate or folder they sit in.
    if (path === MOCKUP_TEMPLATE || path.startsWith("apps/gui/assets/fonts/")) return null;
    const dir = path.match(packageTest)?.[1] ?? path.match(packageDir)?.[0];
    // The updater's tests read dawsu.iss as well.
    if (architectureTest.test(path) || (isReleaseFile(path) && path !== "installer/dawsu.iss")) {
      affected.add("dawsu-test-support");
      continue;
    }
    if (!dir) {
      if (path.endsWith(".md") || /^(?:docs|\.claude|\.agents|\.github)\//.test(path)) continue;
      return null; // Cargo.toml, Cargo.lock, tests/fixtures, assets, native, tools and the like
    }
    const name = byDir.get(dir);
    if (!name || /\/(?:Cargo\.toml|build\.rs)$/.test(path)) return null;
    // Other packages can embed fixtures from this tree (e.g. the GUI reads drum_clicks.csv).
    if (path.endsWith(".md") || isTestOnlyPath(path)) affected.add(name);
    else addWithUsers(name);
  }
  if (affected.size === 0) return null;
  affected.add("dawsu-test-support"); // its tests read the source of every other crate
  return [...affected].sort();
}

// True when a change touches code that only exists with the GUI Test Helper's feature on.
export function touchesTestHelper(changedPaths, readText) {
  return changedPaths.some(changed => {
    const path = String(changed).replaceAll("\\", "/");
    const ownerPath = path.replace(/^tests\//, "");
    if (ownerPath.startsWith("crates/dawsu-test-helper/") || path.includes("/test_helper")) return true;
    return /^(?:apps\/gui|crates\/dawsu-application)\/.*\.rs$/.test(ownerPath) && /(?:test|beta)-helper|HelperPreferences/.test(readText(path));
  });
}

// The newest commit of the branch (newest first) that already passed.
export function lastPassedCommit(branchCommits, passed) {
  return branchCommits.find(commit => passed.has(commit)) ?? null;
}

// Why --auto stops before the next Rust step, or "" to go on. results: the steps so far.
export function stopEarlyReason(results, auto) {
  const failed = auto && results.find(item => item.status === "FAIL" && /^(?:Format check|Clippy lints|Structure tests)/.test(item.label));
  return failed ? `${failed.label.split(" (")[0]} failed: fix it and run again` : "";
}

// Steps 2-4d. affected: null runs every step in full.
export function rustSteps({ affected = null, helperTouched = true, nextest = false } = {}) {
  const testStep = (name, scope) => {
    const args = [...(nextest ? ["nextest", "run"] : ["test"]), ...scope, "--locked", "--no-fail-fast"];
    return { label: `${name} (cargo ${args.join(" ")})`, args };
  };
  const others = affected?.filter(name => name !== "dawsu-test-support") ?? [];
  const [helperLints, helperTests] = featureOnChecks({ nextest });
  return [
    {
      label: "Clippy lints (cargo clippy --workspace --all-targets --locked -- -D warnings)",
      args: ["clippy", "--workspace", "--all-targets", "--locked", "--", "-D", "warnings"],
    },
    ...(affected ? [testStep("Structure tests", ["-p", "dawsu-test-support"])] : [testStep("Rust tests", ["--workspace"])]),
    ...(others.length > 0 ? [testStep("Rust tests", others.flatMap(name => ["-p", name]))] : []),
    affected
      ? { ...EDITOR_BUILD, skip: "Clippy and the checks below type-check the editor; GitHub builds it" }
      : EDITOR_BUILD,
    ...FEATURE_OFF_CHECKS,
    helperLints,
    affected && !helperTouched ? { ...helperTests, skip: "no changed file names the GUI Test Helper; GitHub runs them" } : helperTests,
  ];
}

export function parsePorcelainZ(output) {
  if (!output) return [];
  const tokens = String(output).split("\0");
  const paths = [];
  for (let i = 0; i < tokens.length; i++) {
    const entry = tokens[i];
    if (entry.length < 4) continue;
    const x = entry[0];
    const y = entry[1];
    const path = entry.slice(3);
    if (path) paths.push(path);
    if (x === "R" || x === "C" || y === "R" || y === "C") {
      const orig = tokens[++i];
      if (orig) paths.push(orig);
    }
  }
  return paths;
}

function parseCliArgs(argv) {
  const opts = {
    auto: false,
    uiOnly: false,
    withEveryday: false,
    nextest: null,
    help: false,
  };
  for (const arg of argv) {
    if (arg === "--auto") opts.auto = true;
    else if (arg === "--ui-only") opts.uiOnly = true;
    else if (arg === "--with-everyday") opts.withEveryday = true;
    else if (arg === "--nextest") opts.nextest = true;
    else if (arg === "--no-nextest") opts.nextest = false;
    else if (arg === "--help" || arg === "-h") opts.help = true;
    else throw new Error(`Unknown argument: ${arg}`);
  }
  return opts;
}

export function resolveUseNextest(nextestOpt, hasNextest) {
  return nextestOpt === null ? Boolean(hasNextest) : Boolean(nextestOpt);
}

function isNextestInstalled(rustEnv) {
  const res = spawnSync("cargo", ["nextest", "--version"], { cwd: repo, env: rustEnv, encoding: "utf8" });
  return res.status === 0;
}

function printHelp() {
  console.log(`Usage: node tools/verify-handoff.mjs [options]

Options:
  --auto           Check only what the change can break: skip the Rust checks when no Rust/Cargo files changed, test only the affected crates otherwise, and start from the last commit of the branch that passed. Leave it out to check everything (releases)
  --ui-only        Unconditionally skip the format check, Clippy, Rust tests, the editor build, the feature-off checks, the GUI Test Helper checks and the node tests
  --with-everyday  Report SKIP reminder for manual native checklist (egui_kittest runs in cargo test)
  --nextest        Use cargo nextest run --workspace --locked --no-fail-fast for Rust tests (auto-detected by default when installed)
  --no-nextest     Force cargo test instead of cargo nextest run even when nextest is installed
  --help, -h       Show this help and exit`);
}

function git(args) {
  return spawnSync("git", args, { cwd: repo, encoding: "utf8" });
}

function section(title) {
  console.log(`\n=== ${title} ===`);
}

function buildRustEnv() {
  return process.env;
}

function ensureSccacheServer(rustEnv) {
  const wrapper = String(rustEnv.RUSTC_WRAPPER ?? "").trim();
  let active = wrapper.toLowerCase().includes("sccache");
  if (!active) {
    const cargoHome = rustEnv.CARGO_HOME?.trim() || join(homedir(), ".cargo");
    for (const name of ["config.toml", "config"]) {
      const cfgPath = join(cargoHome, name);
      if (existsSync(cfgPath)) {
        try {
          if (readFileSync(cfgPath, "utf8").toLowerCase().includes("sccache")) {
            active = true;
            break;
          }
        } catch {}
      }
    }
  }
  if (!active) return;

  const candidates = [];
  if (wrapper.toLowerCase().includes("sccache")) candidates.push(wrapper);
  if (process.platform === "win32" && process.env.LOCALAPPDATA) {
    candidates.push(join(process.env.LOCALAPPDATA, "Microsoft", "WinGet", "Links", "sccache.exe"));
  }
  candidates.push("sccache");
  const bin = candidates.find((c, i) => i === candidates.length - 1 || existsSync(c));
  try {
    spawnSync(bin, ["--start-server"], { cwd: repo, env: rustEnv, stdio: "ignore" });
  } catch {}
}

function runCommand(label, command, args, options = {}) {
  section(label);
  const t0 = Date.now();
  const result = spawnSync(command, args, {
    cwd: options.cwd ?? repo,
    env: options.env ?? process.env,
    stdio: "inherit",
    shell: options.shell ?? false,
  });
  const seconds = ((Date.now() - t0) / 1000).toFixed(1);
  if (result.error) {
    console.error(`FAIL: ${label} could not start (${result.error.message})`);
    return { label, status: "FAIL", seconds };
  }
  const ok = result.status === 0;
  console.log(`${ok ? "PASS" : "FAIL"}: ${label} (${seconds}s, exit ${result.status ?? "signal"})`);
  return { label, status: ok ? "PASS" : "FAIL", seconds };
}

// Starts a node test file next to the cargo steps. Its output goes to a file, because the cargo steps
// block this process; call the returned function to wait for the result and print it.
function startNodeTest(file) {
  const label = nodeTestLabel(file);
  const dir = mkdtempSync(join(tmpdir(), "dawsu-gate-"));
  const log = join(dir, "output.txt");
  const fd = openSync(log, "w");
  const child = spawn(process.execPath, ["--test", file], { cwd: repo, stdio: ["ignore", fd, fd] });
  const done = new Promise(resolveDone => {
    child.on("error", error => resolveDone({ status: null, error }));
    child.on("close", status => resolveDone({ status }));
  });
  return async () => {
    section(label);
    const { status, error } = await done;
    closeSync(fd);
    const output = readFileSync(log, "utf8");
    try {
      rmSync(dir, { recursive: true, force: true });
    } catch {
      // Another program (a virus scanner) still has the file open; the temp folder may stay.
    }
    process.stdout.write(output);
    if (error) console.error(`could not start (${error.message})`);
    const ms = Number(output.match(/duration_ms (\d+(?:\.\d+)?)\s*$/)?.[1] ?? 0);
    const seconds = (ms / 1000).toFixed(1);
    const result = status === 0 ? "PASS" : "FAIL";
    console.log(`${result}: ${label} (${seconds}s next to the other steps, exit ${status ?? "signal"})`);
    return { label, status: result, seconds };
  };
}

function workspacePackages() {
  const res = spawnSync("cargo", ["metadata", "--no-deps", "--format-version", "1", "--locked"], {
    cwd: repo,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
  if (res.status !== 0) return null;
  const { packages } = JSON.parse(res.stdout);
  return packages.map(pkg => ({
    name: pkg.name,
    dir: relative(repo, dirname(pkg.manifest_path)).replaceAll("\\", "/"),
    deps: pkg.dependencies.map(dep => dep.name),
  }));
}

// One commit per line, shared by all worktrees of this clone. Never committed.
function passedCommitsFile() {
  const res = git(["rev-parse", "--path-format=absolute", "--git-common-dir"]);
  return res.status === 0 ? join(res.stdout.trim(), "dawsu-gate-passed.txt") : null;
}

function readPassedCommits() {
  const file = passedCommitsFile();
  if (!file || !existsSync(file)) return new Set();
  return new Set(readFileSync(file, "utf8").split(/\r?\n/).filter(Boolean));
}

function readRepoText(path) {
  try {
    return readFileSync(join(repo, path), "utf8");
  } catch {
    return ""; // deleted file
  }
}

function countCratesAtRef(ref) {
  const res = git(["ls-tree", "-d", "--name-only", ref, "crates/"]);
  if (res.status !== 0) return null;
  return res.stdout
    .split(/\r?\n/)
    .map(line => line.trim())
    .filter(Boolean).length;
}

function countCratesOnDisk() {
  const cratesPath = join(repo, "crates");
  if (!existsSync(cratesPath)) return 0;
  return readdirSync(cratesPath, { withFileTypes: true }).filter(entry => entry.isDirectory()).length;
}

function classifySensitivePath(filePath) {
  const normalized = filePath.replaceAll("\\", "/");
  const reasons = [];
  if (normalized === "Cargo.toml" || normalized.endsWith("/Cargo.toml")) {
    reasons.push("Cargo.toml");
  }
  if (normalized === "Cargo.lock" || normalized.endsWith("/Cargo.lock")) {
    reasons.push("Cargo.lock");
  }
  return reasons;
}

async function main() {
  let opts;
  try {
    opts = parseCliArgs(process.argv.slice(2));
  } catch (error) {
    console.error(error.message);
    printHelp();
    process.exitCode = 1;
    return;
  }

  if (opts.help) {
    printHelp();
    return;
  }

  const started = Date.now();
  const results = [];
  const rustEnv = buildRustEnv();

  // 1. Provenance and git status
  section("Git status");
  const branchRes = git(["rev-parse", "--abbrev-ref", "HEAD"]);
  const headRes = git(["rev-parse", "--short", "HEAD"]);
  const branch = branchRes.status === 0 ? branchRes.stdout.trim() : "unknown";
  const head = headRes.status === 0 ? headRes.stdout.trim() : "unknown";
  console.log(`repo:   ${repo}`);
  console.log(`branch: ${branch} (${head})`);

  const statusRes = git(["status", "--porcelain"]);
  const dirtyLines = statusRes.status === 0
    ? statusRes.stdout.split(/\r?\n/).filter(line => line.trim().length > 0)
    : [];

  if (statusRes.status !== 0) {
    console.warn("WARN: could not read git status.");
    results.push({ label: "git status", status: "WARN", seconds: "0.0" });
  } else if (dirtyLines.length === 0) {
    console.log("PASS: working tree is clean.");
    results.push({ label: "git status", status: "PASS", seconds: "0.0" });
  } else {
    console.warn(`WARN: working tree has ${dirtyLines.length} uncommitted change(s):`);
    for (const line of dirtyLines) console.warn(`  ${line}`);
    results.push({ label: "git status", status: "WARN", seconds: "0.0" });
  }

  // Resolve baseRef before diff checks & --auto
  let baseRef = "origin/main";
  if (git(["rev-parse", "--verify", baseRef]).status !== 0) {
    if (git(["rev-parse", "--verify", "main"]).status === 0) {
      console.warn("WARN: origin/main not found; falling back to local main.");
      baseRef = "main";
    } else {
      baseRef = null;
      console.warn("WARN: neither origin/main nor main ref was found; skipping diff summary.");
    }
  }

  let committedFiles = [];
  let diffOk = false;
  if (baseRef) {
    const diffFilesRes = git(["diff", "--name-only", "--no-renames", "-z", `${baseRef}...HEAD`]);
    if (diffFilesRes.status === 0) {
      diffOk = true;
      committedFiles = diffFilesRes.stdout.split("\0").filter(Boolean);
    } else {
      console.warn(`WARN: git diff --name-only --no-renames -z ${baseRef}...HEAD failed; cannot skip Rust checks with --auto.`);
    }
  }

  const uallStatusRes = git(["status", "--porcelain", "-uall", "-z"]);
  const statusOk = uallStatusRes.status === 0;
  if (!statusOk) {
    console.warn("WARN: git status --porcelain -uall -z failed; cannot skip Rust checks with --auto.");
  }
  const dirtyPaths = statusOk ? parsePorcelainZ(uallStatusRes.stdout) : [];

  // --auto: an earlier commit of this branch that passed is a nearer base than origin/main.
  const fullHead = git(["rev-parse", "HEAD"]).stdout?.trim() ?? "";
  let changedPaths = [...new Set([...committedFiles, ...dirtyPaths])];
  let passedBase = null;
  if (opts.auto && !opts.uiOnly && baseRef && diffOk && statusOk) {
    const branchCommits = git(["rev-list", "--first-parent", `${baseRef}..HEAD`]).stdout?.split(/\r?\n/).filter(Boolean) ?? [];
    const candidate = lastPassedCommit(branchCommits, readPassedCommits());
    const sinceRes = candidate ? git(["diff", "--name-only", "--no-renames", "-z", candidate, "HEAD"]) : null;
    if (sinceRes?.status === 0) {
      passedBase = candidate;
      changedPaths = [...new Set([...sinceRes.stdout.split("\0").filter(Boolean), ...dirtyPaths])];
      console.log(`Commit ${candidate.slice(0, 8)} of this branch already passed; checking the ${changedPaths.length} file(s) changed since.`);
    }
  }

  const alreadyPassed = passedBase !== null && changedPaths.length === 0;
  let skipRustChecks = false;
  let skipReason = "";
  let affected = null;
  if (opts.uiOnly) {
    skipRustChecks = true;
    skipReason = "--ui-only passed";
  } else if (opts.auto && baseRef && diffOk && statusOk) {
    if (alreadyPassed) {
      skipRustChecks = true;
      skipReason = "this commit already passed";
    } else if (autoSkipsRustChecks(changedPaths)) {
      skipRustChecks = true;
      skipReason = `no Rust/Cargo files changed vs ${passedBase ? passedBase.slice(0, 8) : "base"}`;
    } else if (changedPaths.length > 0) {
      const packages = workspacePackages();
      affected = packages && affectedPackages(changedPaths, packages);
      console.log(affected ? `Crates to test: ${affected.join(", ")}` : "The change can affect every crate: running every step in full.");
    }
  }

  // 1b. The format check. Never with --ui-only: tests/tools/verify-handoff.test.mjs runs this script with
  // --ui-only and expects a pass whatever the formatting of the tree.
  if (opts.uiOnly) {
    section(FMT_CHECK.label);
    console.log(`SKIP: ${FMT_CHECK.label} (--ui-only passed)`);
    results.push({ label: FMT_CHECK.label, status: "SKIP", seconds: "0.0" });
  } else {
    results.push(runCommand(FMT_CHECK.label, "cargo", FMT_CHECK.args, { env: rustEnv }));
  }

  // 4c. The tool tests start here and run next to the cargo steps; their results come after them.
  // Never with --ui-only: tests/tools/verify-handoff.test.mjs runs this script with --ui-only, so running
  // them there would start this script again without end.
  const nodeSkip = opts.uiOnly ? "--ui-only passed" : alreadyPassed ? "this commit already passed" : "";
  const nodeTests = nodeSkip ? [] : NODE_TEST_FILES.map(startNodeTest);

  // 2-4. Rust Clippy, workspace tests and the editor build
  let sccacheStarted = false;
  const startSccacheOnce = () => {
    if (!sccacheStarted) {
      sccacheStarted = true;
      ensureSccacheServer(rustEnv);
    }
  };

  const useNextest = resolveUseNextest(opts.nextest, skipRustChecks ? false : isNextestInstalled(rustEnv));
  const steps = rustSteps({ affected, helperTouched: !affected || touchesTestHelper(changedPaths, readRepoText), nextest: useNextest });
  if (skipRustChecks) section("Rust Clippy, Workspace Tests & Editor Build");
  else startSccacheOnce();
  for (const step of steps) {
    const reason = skipRustChecks ? skipReason : step.skip || stopEarlyReason(results, opts.auto);
    if (reason) {
      console.log(`SKIP: ${step.label} (${reason})`);
      results.push({ label: step.label, status: "SKIP", seconds: "0.0" });
    } else {
      results.push(runCommand(step.label, "cargo", step.args, { env: rustEnv }));
    }
  }

  for (const finish of nodeTests) results.push(await finish());
  if (nodeSkip) {
    for (const label of NODE_TEST_FILES.map(nodeTestLabel)) {
      section(label);
      console.log(`SKIP: ${label} (${nodeSkip})`);
      results.push({ label, status: "SKIP", seconds: "0.0" });
    }
  }

  // 5. Built-editor smoke check (--with-everyday): headless UI smoke runs inside cargo test
  // via egui_kittest (tests/apps/gui/unit/smoke_tests/); OS window/audio/picker flows use the
  // manual checklist on a copied map.
  if (opts.withEveryday) {
    const label = "Everyday check (manual native checklist)";
    section(label);
    console.log("SKIP: headless UI smoke runs in `cargo test` via egui_kittest (tests/apps/gui/unit/smoke_tests/); run the manual checklist on a copied map for real window/audio/picker flows.");
    results.push({ label, status: "SKIP", seconds: "0.0" });
  }

  // 6. Diff stat against origin/main...HEAD, sensitive-file flags, and crate-count notes
  section(`Diff summary (${baseRef ?? "origin/main"}...HEAD)`);
  const flags = [];
  const notes = [];
  if (baseRef) {
    const diffStatRes = git(["diff", "--stat", `${baseRef}...HEAD`]);
    if (diffStatRes.status === 0) {
      const statOut = diffStatRes.stdout?.trim() ?? "";
      console.log(statOut || "(no committed diff between " + baseRef + " and HEAD)");
    } else {
      console.warn(`WARN: git diff --stat ${baseRef}...HEAD failed.`);
    }

    for (const file of committedFiles) {
      const reasons = classifySensitivePath(file);
      if (reasons.length > 0) {
        flags.push(`[committed ${reasons.join(", ")}] ${file}`);
      }
    }

    const baseCrates = countCratesAtRef(baseRef);
    const headCrates = countCratesAtRef("HEAD");
    const diskCrates = countCratesOnDisk();
    if (baseCrates !== null && headCrates !== null && baseCrates !== headCrates) {
      notes.push(`[crates/ count changed] ${baseRef}: ${baseCrates} -> HEAD: ${headCrates} (check the crate's AGENTS.md and tests/crates/<crate>/architecture.rs)`);
    }
    if (headCrates !== null && diskCrates !== headCrates) {
      notes.push(`[crates/ count changed in working tree] HEAD: ${headCrates} -> disk: ${diskCrates} (check the crate's AGENTS.md and tests/crates/<crate>/architecture.rs)`);
    }
  }

  // Also flag uncommitted sensitive files so they are caught before commit.
  for (const filePath of dirtyPaths) {
    const reasons = classifySensitivePath(filePath);
    if (reasons.length > 0) {
      flags.push(`[uncommitted ${reasons.join(", ")}] ${filePath}`);
    }
  }

  section("Handoff risk flags");
  if (flags.length === 0) {
    console.log("None — no edits to Cargo.toml or Cargo.lock.");
  } else {
    for (const flag of flags) console.warn(`FLAG: ${flag}`);
  }
  for (const note of notes) console.log(`NOTE: ${note}`);

  // Summary
  section("Handoff verification summary");
  for (const item of results) {
    console.log(`  [${item.status.padEnd(4)}] ${item.label} (${item.seconds}s)`);
  }
  const totalSeconds = ((Date.now() - started) / 1000).toFixed(1);
  const failed = results.filter(item => item.status === "FAIL");
  console.log(`Total time: ${totalSeconds}s — ${failed.length === 0 ? "ALL CHECKS PASSED" : `${failed.length} CHECK(S) FAILED`}`);

  if (failed.length > 0) {
    process.exitCode = 1;
    return;
  }

  // Note the pass only for exactly the commit that was checked: clean before, clean and unmoved after.
  // Never after skipped Rust checks: the next run must still look at the files this one left out.
  const endStatus = git(["status", "--porcelain"]);
  const clean = statusRes.status === 0 && dirtyLines.length === 0 && endStatus.status === 0 && endStatus.stdout.trim() === "";
  const passedFile = passedCommitsFile();
  if (skipRustChecks || !fullHead || !passedFile) return;
  if (clean && git(["rev-parse", "HEAD"]).stdout?.trim() === fullHead) {
    if (!readPassedCommits().has(fullHead)) appendFileSync(passedFile, `${fullHead}\n`);
  } else {
    console.log("NOTE: files or HEAD changed before or during this run, so the next --auto run cannot start from it.");
  }
}

const thisFile = fileURLToPath(import.meta.url);
const entryFile = process.argv[1] ? resolve(process.argv[1]) : "";
const isEntry = process.platform === "win32"
  ? entryFile.toLowerCase() === thisFile.toLowerCase()
  : entryFile === thisFile;
if (isEntry) {
  await main();
}
