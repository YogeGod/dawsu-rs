import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import {
  FEATURE_OFF_CHECKS,
  NODE_TEST_FILES,
  autoSkipsRustChecks,
  isRustAffectingPath,
  nodeTestLabel,
  parsePorcelainZ,
  resolveTargetDir,
} from "./verify-handoff.mjs";

const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const verifierPath = join(repoRoot, "tools", "verify-handoff.mjs");

test("resolveTargetDir gives precedence to envTargetDir, then metadataTargetDir, then repo/target", () => {
  assert.equal(
    resolveTargetDir({
      envTargetDir: "E:\\dev-caches\\cargo-target",
      metadataTargetDir: "E:\\other\\target",
      repoDir: repoRoot,
    }),
    resolve(repoRoot, "E:\\dev-caches\\cargo-target")
  );
  assert.equal(
    resolveTargetDir({
      envTargetDir: "custom-target",
      metadataTargetDir: "E:\\other\\target",
      repoDir: repoRoot,
    }),
    resolve(repoRoot, "custom-target")
  );
  assert.equal(
    resolveTargetDir({
      envTargetDir: "   ",
      metadataTargetDir: "E:\\dev-caches\\cargo-target",
      repoDir: repoRoot,
    }),
    resolve(repoRoot, "E:\\dev-caches\\cargo-target")
  );
  assert.equal(
    resolveTargetDir({
      envTargetDir: "",
      metadataTargetDir: "",
      repoDir: repoRoot,
    }),
    join(repoRoot, "target")
  );
});

test("isRustAffectingPath returns false for docs, scripts, and empty inputs", () => {
  const nonRustPaths = [
    "",
    null,
    undefined,
    "AGENTS.md",
    "docs/PRODUCT.md",
    "crates/dawsu-editor/AGENTS.md",
    "crates/dawsu-hitsounding/drum-map-presets/README.md",
    "tests/fixtures/save-pack/README.md",
    "crates/dawsu-editor-composer/tests/fixtures/classic-3.1.4/PROVENANCE.md",
    "apps/native/tests/README.md",
    "tools/verify-handoff.mjs",
    "tools/setup-worktree.ps1",
  ];
  for (const p of nonRustPaths) {
    assert.equal(isRustAffectingPath(p), false, `expected false for ${String(p)}`);
  }
});

test("isRustAffectingPath returns true for Rust, Cargo, clippy, assets, icons, cases, fixtures, and Windows paths", () => {
  const rustPaths = [
    "crates/dawsu-application/src/lib.rs",
    "apps/native/src/main.rs",
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "crates/dawsu-application/clippy.toml",
    ".clippy.toml",
    ".cargo/config.toml",
    "apps/native/assets/fonts/Inter-Variable.ttf",
    "apps/native/icons/icon.png",
    "apps/native/src/cases/snap.json",
    "apps/native/src/cases/tokens.css",
    "assets/osu-defaults-cc-by-nc/normal-hitnormal.wav",
    "crates/dawsu-hitsounding/drum-map-presets/Two kicks.dawsudrum",
    "crates/dawsu-application/tests/project-fixture.osu",
    "apps/native/tests/fixture.osu",
    "crates/dawsu-editor/tests/fixtures/command-ids-3.1.x.txt",
    "crates/dawsu-editor-composer/tests/fixtures/classic-3.1.4/create.json",
    "tests/fixtures/save-pack/synthetic/v128-lazer-style.osu",
    "installer/dawsu.iss",
    "././apps/native/icons/icon.png",
    ".\\apps\\native\\icons\\icon.ico",
    "crates\\dawsu-application\\src\\lib.rs",
  ];
  for (const p of rustPaths) {
    assert.equal(isRustAffectingPath(p), true, `expected true for ${p}`);
  }
});

test("tools/verify-handoff.mjs --help exits 0 and lists supported flags", () => {
  const res = spawnSync(process.execPath, [verifierPath, "--help"], {
    cwd: repoRoot,
    encoding: "utf8",
  });
  assert.equal(res.status, 0, `expected exit 0, got ${res.status}: ${res.stderr}`);
  for (const flag of ["--auto", "--ui-only", "--with-everyday", "--nextest"]) {
    assert.ok(res.stdout.includes(flag), `expected help output to mention ${flag}`);
  }
});

test("tools/verify-handoff.mjs --ui-only --with-everyday skips Clippy, Rust tests, dawsu-native build, and everyday check", () => {
  const res = spawnSync(process.execPath, [verifierPath, "--ui-only", "--with-everyday"], {
    cwd: repoRoot,
    encoding: "utf8",
  });
  assert.equal(res.status, 0, `expected exit 0, got ${res.status}: ${res.stderr}`);
  assert.match(res.stdout, /\[SKIP\] Clippy lints/);
  assert.match(res.stdout, /\[SKIP\] Rust tests/);
  assert.match(res.stdout, /\[SKIP\] Editor build \(cargo build -p dawsu-native --locked\)/);
  assert.match(res.stdout, /\[SKIP\] Everyday check \(manual native checklist\)/);
  for (const check of FEATURE_OFF_CHECKS) {
    assert.ok(res.stdout.includes(`[SKIP] ${check.label}`), `expected SKIP for ${check.label}`);
  }
  for (const file of NODE_TEST_FILES) {
    assert.ok(res.stdout.includes(`[SKIP] ${nodeTestLabel(file)}`), `expected SKIP for ${file}`);
  }
  assert.match(res.stdout, /ALL CHECKS PASSED/);
});

test("the full gate checks the workspace and the editor without default features", () => {
  const argLists = FEATURE_OFF_CHECKS.map(check => check.args.join(" "));
  assert.deepEqual(argLists, [
    "check --workspace --no-default-features --locked",
    "check -p dawsu-native --no-default-features --locked",
  ]);
  for (const check of FEATURE_OFF_CHECKS) {
    assert.ok(check.label.includes(`cargo ${check.args.join(" ")}`), `label names its command: ${check.label}`);
  }
});

test("the full gate runs both tool test files, and they exist", () => {
  assert.deepEqual(NODE_TEST_FILES, ["tools/verify-handoff.test.mjs", "tools/mv-oracle/oracle.test.mjs"]);
  for (const file of NODE_TEST_FILES) {
    assert.ok(existsSync(join(repoRoot, file)), `missing ${file}`);
    assert.equal(nodeTestLabel(file), `Node tests (node --test ${file})`);
  }
});

test("tools/verify-handoff.mjs exits 1 on unknown flag", () => {
  const res = spawnSync(process.execPath, [verifierPath, "--unknown-flag"], {
    cwd: repoRoot,
    encoding: "utf8",
  });
  assert.equal(res.status, 1, `expected exit 1, got ${res.status}`);
  assert.match(res.stderr, /Unknown argument: --unknown-flag/);
});

test("parsePorcelainZ parses NUL-delimited entries including spaces, arrows, renames, and copies", () => {
  assert.deepEqual(parsePorcelainZ(""), []);
  assert.deepEqual(
    parsePorcelainZ(" M tools/verify-handoff.mjs\0"),
    ["tools/verify-handoff.mjs"]
  );
  assert.deepEqual(
    parsePorcelainZ(" M crates/dawsu-hitsounding/drum-map-presets/Two kicks.dawsudrum\0"),
    ["crates/dawsu-hitsounding/drum-map-presets/Two kicks.dawsudrum"]
  );
  assert.deepEqual(
    parsePorcelainZ("?? docs/a -> b.md\0"),
    ["docs/a -> b.md"]
  );
  const renamedFromRust = parsePorcelainZ("R  docs/old.txt\0crates/dawsu-foundation/src/old.rs\0");
  assert.deepEqual(renamedFromRust, ["docs/old.txt", "crates/dawsu-foundation/src/old.rs"]);
  assert.equal(renamedFromRust.some(isRustAffectingPath), true);
  assert.deepEqual(
    parsePorcelainZ("RM docs/renamed.md\0Cargo.toml\0"),
    ["docs/renamed.md", "Cargo.toml"]
  );
  assert.deepEqual(
    parsePorcelainZ("C  docs/copy.md\0apps/native/icons/icon.png\0"),
    ["docs/copy.md", "apps/native/icons/icon.png"]
  );
});

test("isRustAffectingPath counts tools/semver-pe.ps1, which dawsu-updater tests include and run", () => {
  assert.equal(isRustAffectingPath("tools/semver-pe.ps1"), true);
  assert.equal(isRustAffectingPath("tools\\semver-pe.ps1"), true);
});

test("autoSkipsRustChecks skips only when a non-empty change set has no Rust-affecting path", () => {
  assert.equal(autoSkipsRustChecks([]), false, "an empty diff (HEAD at the base, e.g. on main) must run the full gate");
  assert.equal(autoSkipsRustChecks(["docs/README.md", "tools/setup-worktree.ps1"]), true);
  assert.equal(autoSkipsRustChecks(["docs/README.md", "crates/dawsu-audio/src/lib.rs"]), false);
});

// IDEA-1: the CC BY-NC osu! default sounds (assets/osu-defaults-cc-by-nc/) must stay behind
// `bundle-osu-defaults`, so a `--no-default-features` build of the editor embeds none of them.
function cargoTree(args) {
  // --color never: CI sets CARGO_TERM_COLOR=always, and ANSI codes break the feature-list parse below.
  const res = spawnSync("cargo", ["tree", "--color", "never", "-p", "dawsu-native", "--locked", ...args], {
    cwd: repoRoot,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
  assert.equal(res.status, 0, `cargo tree failed (exit ${res.status}): ${res.stderr}`);
  assert.match(res.stdout, /dawsu-application/, "cargo tree output must list dawsu-application");
  return res.stdout;
}

// The features cargo turns on for dawsu-application when it builds dawsu-native.
function dawsuApplicationFeatures(extraArgs) {
  const out = cargoTree(["-e", "normal", "--depth", "1", "-f", "{p} [{f}]", ...extraArgs]);
  const line = out.split(/\r?\n/).find(l => /dawsu-application v/.test(l));
  assert.ok(line, `no dawsu-application line in:\n${out}`);
  const list = line.match(/\[([^\]]*)\]\s*$/);
  assert.ok(list, `no feature list on: ${line}`);
  return list[1].split(",").map(f => f.trim()).filter(Boolean);
}

test("dawsu-native --no-default-features does not turn on bundle-osu-defaults", () => {
  const tree = cargoTree(["-e", "features", "--no-default-features"]);
  assert.doesNotMatch(tree, /bundle-osu-defaults/);
  assert.ok(!dawsuApplicationFeatures(["--no-default-features"]).includes("bundle-osu-defaults"));
});

test("the default dawsu-native build still bundles the osu! default sounds", () => {
  const features = dawsuApplicationFeatures([]);
  assert.ok(features.includes("bundle-osu-defaults"), `dawsu-application features: ${features.join(",")}`);
  assert.ok(features.includes("stem-separation"), `dawsu-application features: ${features.join(",")}`);
});

// GUI Test Helper (plan 2026-12-11-gui-test-helper, 3.9 item 3): a default build of the editor never
// links dawsu-test-helper; only `--features test-helper` (test builds) does.
test("a default dawsu-native build never contains the GUI Test Helper", () => {
  const plain = cargoTree(["-e", "normal", "--prefix", "none"]);
  assert.doesNotMatch(plain, /dawsu-test-helper/);
  const helper = cargoTree(["-e", "normal", "--prefix", "none", "--features", "test-helper"]);
  assert.match(helper, /dawsu-test-helper/, "positive control: the test-helper feature pulls in the crate");
  // The bug recorder's GIF writer (S4) is test-build only: `gif` and `color_quant` come in
  // through dawsu-test-helper's `image` features and never into a default build.
  for (const krate of ["gif", "color_quant"]) {
    const line = new RegExp(`^${krate} v`, "m");
    assert.doesNotMatch(plain, line, `${krate} in a default build`);
    assert.match(helper, line, `positive control: the test-helper feature pulls in ${krate}`);
  }
});

// GUI Test Helper (plan 2026-12-11-gui-test-helper, 3.6, S5): tools/make-test-build.ps1 appends to
// builds.json only after the build and the copy both worked, refuses the inspection feature and
// a target folder inside <repo>\target. A fake cargo stands in for the real one: it records each
// call and fails, so no real build runs.
const hasPwsh = process.platform === "win32" && spawnSync("pwsh", ["-NoProfile", "-Command", "exit 0"]).status === 0;

function makeTestBuild(extraArgs, targetDir) {
  const dir = mkdtempSync(join(tmpdir(), "dawsu-make-test-build-"));
  const cargo = join(dir, "fake-cargo.cmd");
  writeFileSync(cargo, `@echo %* >> "%~dp0cargo-calls.txt"\r\n@exit /b 1\r\n`);
  const data = join(dir, "data");
  const out = join(dir, "out");
  const args = ["-NoProfile", "-File", join(repoRoot, "tools", "make-test-build.ps1"), "-Repo", repoRoot, "-RunsDir", join(dir, "runs"),
    "-DataDir", data, "-OutDir", out, "-TargetDir", targetDir ?? join(dir, "target"), "-Cargo", cargo, ...extraArgs];
  const res = spawnSync("pwsh", args, { encoding: "utf8" });
  const result = {
    status: res.status,
    output: `${res.stdout}\n${res.stderr}`,
    cargoCalled: existsSync(join(dir, "cargo-calls.txt")),
    cargoCalls: existsSync(join(dir, "cargo-calls.txt")) ? readFileSync(join(dir, "cargo-calls.txt"), "utf8").trim().split(/\r?\n/) : [],
    buildsJson: existsSync(join(data, "builds.json")),
    checklistJson: existsSync(join(data, "checklist.json")),
    copied: existsSync(join(out, "dawsu-native.exe")) || existsSync(join(out, "dawsu-helper.exe")),
  };
  rmSync(dir, { recursive: true, force: true });
  return result;
}

test("make-test-build.ps1 writes no builds.json entry when the build fails", { skip: !hasPwsh && "needs Windows and pwsh" }, () => {
  const run = makeTestBuild([]);
  assert.notEqual(run.status, 0, run.output);
  assert.ok(run.cargoCalled, `positive control: the script reached the build\n${run.output}`);
  assert.match(run.output, /The app build failed/);
  assert.equal(run.cargoCalls.length, 1, `the script stops at the first failed build\n${run.cargoCalls.join("\n")}`);
  assert.ok(!run.buildsJson && !run.checklistJson, "no list and no builds.json after a failed build");
  assert.ok(!run.copied, "nothing copied after a failed build");
});

test("make-test-build.ps1 refuses the inspection feature and a target folder inside <repo>\\target", { skip: !hasPwsh && "needs Windows and pwsh" }, () => {
  const inspection = makeTestBuild(["-Features", "inspection"]);
  assert.notEqual(inspection.status, 0);
  assert.match(inspection.output, /inspection/);
  assert.ok(!inspection.cargoCalled, "refused before any build");
  const inRepo = makeTestBuild([], join(repoRoot, "target", "test-helper"));
  assert.notEqual(inRepo.status, 0);
  assert.match(inRepo.output, /must be outside/);
  assert.ok(!inRepo.cargoCalled, "refused before any build");
});
