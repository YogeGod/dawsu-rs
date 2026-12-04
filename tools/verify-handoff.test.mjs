import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { dirname, join, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { autoSkipsRustChecks, isRustAffectingPath, parsePorcelainZ, resolveTargetDir } from "./verify-handoff.mjs";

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
  assert.match(res.stdout, /ALL CHECKS PASSED/);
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
