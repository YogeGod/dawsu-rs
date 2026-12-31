import { createHash } from "node:crypto";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { stripVTControlCharacters } from "node:util";
import {
  FEATURE_OFF_CHECKS,
  FMT_CHECK,
  NODE_TEST_FILES,
  affectedPackages,
  autoSkipsRustChecks,
  featureOnChecks,
  isRustAffectingPath,
  isTestOnlyPath,
  lastPassedCommit,
  nodeTestLabel,
  parsePorcelainZ,
  resolveUseNextest,
  rustSteps,
  stopEarlyReason,
  touchesTestHelper,
} from "../../tools/verify-handoff.mjs";

const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const verifierPath = join(repoRoot, "tools", "verify-handoff.mjs");

test("tracked tests live in the root tests tree and mirror their owners", () => {
  const files = spawnSync("git", ["ls-files", "-z"], { cwd: repoRoot, encoding: "utf8" });
  assert.equal(files.status, 0, files.stderr);
  const misplaced = files.stdout.split("\0").filter(path => !path.startsWith("tests/") && (
    /(?:^|\/)tests?\//.test(path) ||
    /\.(?:test|spec)\.[cm]?js$|(?:^|\/)test_[^/]+\.py$|_test\.py$/.test(path) ||
    /(?:^|\/|_)tests?\.(?:rs|cpp|cc|cxx)$|\/test_[^/]+\.(?:cpp|cc|cxx)$/.test(path)
  ));
  assert.deepEqual(misplaced.slice(0, 10), [], "Move tests to tests/<source directory>/");
  for (const group of ["apps", "crates", "native", "tools"]) {
    for (const entry of readdirSync(join(repoRoot, "tests", group), { withFileTypes: true })) {
      if (entry.isDirectory()) assert.ok(existsSync(join(repoRoot, group, entry.name)), `No owner for tests/${group}/${entry.name}`);
    }
  }
});

// Cargo no longer auto-discovers these files once they leave their packages.
test("Cargo registers every integration test under its owning package", () => {
  const res = spawnSync("cargo", ["metadata", "--no-deps", "--format-version", "1", "--locked"], {
    cwd: repoRoot, encoding: "utf8", maxBuffer: 64 * 1024 * 1024,
  });
  assert.equal(res.status, 0, res.stderr);
  for (const pkg of JSON.parse(res.stdout).packages) {
    const [group, owner] = dirname(pkg.manifest_path).replaceAll("\\", "/").split("/").slice(-2);
    if (group === "tests") continue; // UI workbench already lives under tests/.
    const dir = join(repoRoot, "tests", group, owner);
    if (!existsSync(dir)) continue;
    const targets = new Map(pkg.targets.filter(t => t.kind.includes("test")).map(t => [t.name, resolve(t.src_path)]));
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      if (entry.isDirectory() && ["unit", "fixtures"].includes(entry.name)) continue;
      const name = entry.isDirectory() ? entry.name : entry.name.replace(/\.rs$/, "");
      const path = entry.isDirectory() ? join(dir, name, "main.rs") : join(dir, entry.name);
      if (path.endsWith(".rs") && existsSync(path)) {
        assert.equal(targets.get(name), path, `Register ${path} as [[test]] in ${pkg.manifest_path}`);
      }
    }
  }
});

test("Test Helper mockup instructions point to the shipped template and renderer", () => {
  const dir = join(repoRoot, "tools", "test-helper");
  const guide = readFileSync(join(dir, "README.md"), "utf8");
  for (const file of ["mockup-template.html", "render-mockup.ps1"]) {
    assert.ok(existsSync(join(dir, file)), file);
    assert.ok(guide.includes(`](${file})`), file);
  }
  assert.equal(autoSkipsRustChecks(["tools/test-helper/mockup-template.html"]), false);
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
    "tests/crates/dawsu-editor-composer/fixtures/classic-3.1.4/PROVENANCE.md",
    "tests/apps/gui/README.md",
    "tests/ui-workbench/AGENTS.md",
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
    "apps/gui/src/main.rs",
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "crates/dawsu-application/clippy.toml",
    ".clippy.toml",
    ".cargo/config.toml",
    "apps/gui/assets/fonts/Inter-Variable.ttf",
    "apps/gui/icons/icon.png",
    "tests/ui-workbench/assets/icon.png",
    "tests/apps/gui/unit/cases/snap.json",
    "tests/apps/gui/unit/cases/tokens.css",
    "assets/osu-defaults-cc-by-nc/normal-hitnormal.wav",
    "crates/dawsu-hitsounding/drum-map-presets/Two kicks.dawsudrum",
    "tests/crates/dawsu-application/project-fixture.osu",
    "tests/apps/gui/fixture.osu",
    "tests/crates/dawsu-test-helper/fixtures/run-logs/example.md",
    "tests/native/vst3-host/smoke.cpp",
    "tests/crates/dawsu-editor/fixtures/command-ids-3.1.x.txt",
    "tests/crates/dawsu-editor-composer/fixtures/classic-3.1.4/create.json",
    "tests/fixtures/save-pack/synthetic/v128-lazer-style.osu",
    "installer/dawsu.iss",
    "././apps/gui/icons/icon.png",
    ".\\apps\\gui\\icons\\icon.ico",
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
  for (const flag of ["--auto", "--ui-only", "--with-everyday", "--nextest", "--no-nextest"]) {
    assert.ok(res.stdout.includes(flag), `expected help output to mention ${flag}`);
  }
});

test("resolveUseNextest auto-detects nextest unless overridden", () => {
  assert.equal(resolveUseNextest(null, true), true);
  assert.equal(resolveUseNextest(null, false), false);
  assert.equal(resolveUseNextest(true, false), true);
  assert.equal(resolveUseNextest(false, true), false);
});

test("every release packaging script and installer requires the same legal docs", () => {
  const requiredDocs = ["LICENSE", "PRIVACY.md", "README.md", "THIRD-PARTY-NOTICES.md"];
  for (const doc of requiredDocs) {
    assert.ok(existsSync(join(repoRoot, doc)), `missing root legal doc ${doc}`);
  }
  const files = [
    "tools/package-release.ps1",
    "installer/dawsu.iss",
    "tools/package-macos.sh",
    "tools/package-linux.sh",
  ];
  for (const rel of files) {
    const text = readFileSync(join(repoRoot, rel), "utf8");
    for (const doc of requiredDocs) {
      assert.ok(text.includes(doc), `${rel} omits required legal doc ${doc}`);
    }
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
  assert.match(res.stdout, /\[SKIP\] Editor build \(cargo build -p dawsu-native --profile test --locked\)/);
  assert.match(res.stdout, /\[SKIP\] Everyday check \(manual native checklist\)/);
  for (const check of [...FEATURE_OFF_CHECKS, ...featureOnChecks()]) {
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

// The GUI Test Helper is off by default, so the local gate must explicitly enable it.
test("the full gate lints and tests the GUI Test Helper with its feature on", () => {
  const scope = "-p dawsu-native -p dawsu-test-helper --features dawsu-native/test-helper";
  const helperTests = "-p dawsu-native --features dawsu-native/test-helper --locked --no-fail-fast helper";
  assert.deepEqual(featureOnChecks().map(check => check.args.join(" ")), [
    `clippy -p dawsu-application ${scope} --all-targets --locked -- -D warnings`,
    `test ${helperTests}`,
  ]);
  assert.deepEqual(featureOnChecks({ nextest: true }).map(check => check.args.join(" ")), [
    `clippy -p dawsu-application ${scope} --all-targets --locked -- -D warnings`,
    `nextest run ${helperTests}`,
  ]);
  for (const check of [...featureOnChecks(), ...featureOnChecks({ nextest: true })]) {
    assert.ok(check.label.includes(`cargo ${check.args.join(" ")}`), `label names its command: ${check.label}`);
  }
});

const workflowDir = join(repoRoot, ".github", "workflows");
const checks = readFileSync(join(workflowDir, "checks.yml"), "utf8").replace(/\r/g, "");

test("CI runs one build each on Windows and Linux", () => {
  assert.deepEqual(checks.split("\njobs:\n")[1].match(/^  [\w-]+:$/gm), ["  build:"]);
  assert.deepEqual(checks.match(/runs-on: .+/g), ["runs-on: ${{ matrix.os }}"]);
  assert.match(checks, /^      matrix:\n        os: \[windows-2022, ubuntu-22\.04\]$/m);
});

test("CI selects Clang for C and C++ on both runners before building", () => {
  const setup = checks.split("      - name: Build app")[0];
  const windows = setup.split("      - name: Set up Windows")[1].split("      - uses:")[0];
  const linux = setup.split("      - name: Set up Linux")[1].split("      - name:")[0];
  for (const variable of ["CC", "CXX"]) {
    assert.ok(windows.includes(`"${variable}=clang-cl" >> $env:GITHUB_ENV`), variable);
  }
  assert.ok(linux.includes('echo "CC=clang" >> "$GITHUB_ENV"'));
  assert.ok(linux.includes('echo "CXX=clang++" >> "$GITHUB_ENV"'));
});

test("CI builds only the app with its default features", () => {
  assert.deepEqual(checks.match(/^ +run: cargo .+$/gm)?.map(line => line.trim()),
    ["run: cargo build -p dawsu-native --profile test --locked"]);
  assert.doesNotMatch(checks, /nextest|node --test|test-helper|continue-on-error/);
});

test("each CI job uploads its existing app build as one archive", () => {
  assert.ok(checks.includes("./tools/package-release.ps1 -Profile debug -SkipBuild -SkipInstaller -OutputDir dist/ci"));
  assert.ok(checks.includes("bash tools/package-linux.sh --binary target/debug/dawsu-native --out-dir dist/ci"));
  assert.ok(checks.includes("dawsu-ci-windows-x64.zip"));
  assert.ok(checks.includes("dawsu-ci-linux-x64.tar.gz"));
  const uploads = checks.split("uses: actions/upload-artifact@");
  assert.equal(uploads.length, 2);
  assert.ok(uploads[1].includes("path: dist/ci/dawsu-ci-*"));
  assert.match(uploads[1], /archive: false/);
  assert.match(uploads[1], /if-no-files-found: error/);
});

test("only the app build workflow runs on pull requests and pushes to main", () => {
  const workflows = readdirSync(workflowDir).filter(name => {
    if (name === "release.yml") return false; // Tag pushes only.
    const yaml = readFileSync(join(workflowDir, name), "utf8");
    return /^  (?:pull_request(?:_target)?|push):/m.test(yaml);
  });
  assert.deepEqual(workflows, ["checks.yml"]);
  assert.match(checks, /^  pull_request:$/m);
  assert.match(checks, /^  push:\n    branches: \[main\]$/m);
});

test("every outside GitHub action is locked to an exact commit", () => {
  const uses = readdirSync(workflowDir).flatMap(name => readFileSync(join(workflowDir, name), "utf8").split(/\r?\n/)
    .filter(line => /^[^#]*\buses["']?\s*:/.test(line) && !/uses: \.\//.test(line)).map(line => `${name}: ${line.trim()}`));
  assert.ok(uses.length > 0);
  // A tag such as v5 can be moved to other code later; a commit cannot. The tag stays as a comment.
  assert.deepEqual(uses.filter(line => !/uses: [\w.-]+\/[\w./-]+@[0-9a-f]{40} # v\d\S*$/.test(line)), []);
});

test("every file the code tour links to exists", () => {
  const tour = join(repoRoot, "docs", "code-tour.md");
  const links = [...readFileSync(tour, "utf8").matchAll(/\]\(([^)#\s]+)(?:#[^)]*)?\)/g)].map(match => match[1]);
  assert.ok(links.length > 0);
  assert.deepEqual(links.filter(link => !/^https?:/.test(link) && !existsSync(join(dirname(tour), link))), []);
});

const releaseYaml = readFileSync(join(repoRoot, ".github/workflows/release.yml"), "utf8").replace(/\r/g, "");
const [windowsRelease, linuxRelease] = releaseYaml.split("\njobs:\n")[1].split(/^(?=  package-linux:$)/m);

test("the release workflow builds for Windows and Linux and publishes nothing", () => {
  assert.deepEqual(releaseYaml.split("\njobs:\n")[1].match(/^  [\w-]+:$/gm), ["  package-windows:", "  package-linux:"]);
  assert.match(releaseYaml, /^  contents: read$/m);
  assert.doesNotMatch(releaseYaml, /continue-on-error|always\(|gh release|: write/i);
});

test("Windows release validates portable only and propagates build failures", () => {
  assert.match(windowsRelease, /^    runs-on: windows-latest$/m);
  assert.doesNotMatch(windowsRelease, /upload|publish|approved.?packs|innosetup|SkipBuild|cargo build/i);
  assert.deepEqual(windowsRelease.match(/^.*tools\/package-.*$/gm)?.map(line => line.trim()),
    ["./tools/package-release.ps1 -Version $ver -RequireVst3Host -SkipInstaller @channel"]);
});

test("Linux release jobs keep compiled dependencies separate by Ubuntu version", () => {
  const cache = linuxRelease.split("uses: Swatinem/rust-cache@")[1]?.split("\n      - ")[0];
  assert.ok(cache?.includes("key: ${{ matrix.os }}"));
});

test("the standard Linux release uses the CI platform and both packages are started before upload", () => {
  assert.match(linuxRelease, /^    runs-on: \$\{\{ matrix.os \}\}$/m);
  assert.match(linuxRelease, /- os: ubuntu-22\.04\n +suffix: ""/);
  assert.ok(checks.includes("ubuntu-22.04"));
  assert.match(linuxRelease, /- os: ubuntu-24\.04\n +suffix: "-pipewire"/);
  assert.match(linuxRelease, /libpipewire-0\.3-dev/);
  assert.ok(linuxRelease.includes('name: dawsu-linux-x64${{ matrix.suffix }}'));
  const steps = ["cargo build --release", "bash tools/package-linux.sh", "./try/dawsu", "uses: actions/upload-artifact@"];
  assert.deepEqual(steps.map(step => linuxRelease.split(step).length - 1), [1, 1, 1, 1]);
  assert.deepEqual([...steps].sort((a, b) => linuxRelease.indexOf(a) - linuxRelease.indexOf(b)), steps);
  // The whole lines: a package that closes by itself or shows nothing must stop the job.
  for (const stop of ['kill -0 "$app" || { echo "dawsu! closed by itself" >&2; exit 1; }', '[ "$colours" -gt 100 ] || { echo "dawsu! shows no window" >&2; exit 1; }'])
    assert.ok(linuxRelease.includes(`\n          ${stop}\n`), stop);
});

const packDigest = "dbe67c56fddee7536b3ec5060d99581d73e22609c9bacad201eb3ce9bef91de4";
const sha256 = bytes => createHash("sha256").update(bytes).digest("hex");
test("Setup pins exactly the reviewed manifest", () => {
  const manifest = readFileSync(join(repoRoot, "installer/approved-packs.sha256"));
  assert.equal(sha256(manifest), packDigest);
  assert.equal(manifest.toString().trimEnd().split("\n").length, 165);
  assert.ok(readFileSync(join(repoRoot, "tools/approved-packs.ps1"), "utf8").includes(packDigest));
});

test("the full gate runs both tool test files, and they exist", () => {
  assert.deepEqual(NODE_TEST_FILES, ["tests/tools/verify-handoff.test.mjs", "tests/tools/mv-oracle/oracle.test.mjs"]);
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
    parsePorcelainZ("C  docs/copy.md\0apps/gui/icons/icon.png\0"),
    ["docs/copy.md", "apps/gui/icons/icon.png"]
  );
});

test("isRustAffectingPath counts every file that Rust tests read or embed next to the code", () => {
  for (const path of [
    "native/vst3-host/host.cpp",
    "crates/dawsu-sound-sets/hitsound-packs/kick.wav",
    "tests/crates/dawsu-application/unit/tests/project_workflow/drum_clicks.csv",
    "tools/test-helper/mockup-template.html",
  ]) {
    assert.equal(isRustAffectingPath(path), true, path);
  }
});

test("isRustAffectingPath counts tools/semver-pe.ps1, which dawsu-updater tests include and run", () => {
  assert.equal(isRustAffectingPath("tools/semver-pe.ps1"), true);
  assert.equal(isRustAffectingPath("tools\\semver-pe.ps1"), true);
});

test("autoSkipsRustChecks skips only when a non-empty change set has no Rust-affecting path", () => {
  assert.equal(autoSkipsRustChecks(["tests/tools/verify-handoff.test.mjs"]), true);
  assert.equal(autoSkipsRustChecks([]), false, "an empty diff (HEAD at the base, e.g. on main) must run the full gate");
  assert.equal(autoSkipsRustChecks(["docs/README.md", "tools/setup-worktree.ps1"]), true);
  assert.equal(autoSkipsRustChecks(["docs/README.md", "crates/dawsu-audio/src/lib.rs"]), false);
});

// --auto tests only what a change can break. Every case that is not clearly inside one crate must
// fall back to null, which means "test everything".
const samplePackages = [
  { name: "dawsu-foundation", dir: "crates/dawsu-foundation", deps: [] },
  { name: "dawsu-audio", dir: "crates/dawsu-audio", deps: ["dawsu-foundation"] },
  { name: "dawsu-hitsounding", dir: "crates/dawsu-hitsounding", deps: ["dawsu-foundation"] },
  { name: "dawsu-application", dir: "crates/dawsu-application", deps: ["dawsu-audio", "dawsu-hitsounding"] },
  { name: "dawsu-native", dir: "apps/gui", deps: ["dawsu-application"] },
];

test("affectedPackages tests the changed crate, every crate that uses it, and dawsu-test-support", () => {
  const run = (...paths) => affectedPackages(paths, samplePackages);
  assert.deepEqual(run("tests/crates/dawsu-foundation/unit/midi.rs"), ["dawsu-foundation", "dawsu-test-support"]);
  assert.deepEqual(run("tests\\crates\\dawsu-audio\\fixtures\\tone.wav"), ["dawsu-application", "dawsu-audio", "dawsu-native", "dawsu-test-support"]);
  assert.deepEqual(run("tests/crates/dawsu-application/unit/tests/project_workflow/drum_clicks.csv"), ["dawsu-application", "dawsu-native", "dawsu-test-support"]);
  assert.deepEqual(run("apps/gui/src/roll.rs"), ["dawsu-native", "dawsu-test-support"]);
  assert.deepEqual(run("tests/apps/gui/unit/smoke_tests/x.rs"), ["dawsu-native", "dawsu-test-support"]);
  assert.deepEqual(run("crates\\dawsu-audio\\src\\lib.rs"), ["dawsu-application", "dawsu-audio", "dawsu-native", "dawsu-test-support"]);
  assert.deepEqual(run("crates/dawsu-foundation/src/midi.rs"), [...samplePackages.map(p => p.name), "dawsu-test-support"].sort());
  assert.deepEqual(run("tests/crates/dawsu-hitsounding/copy.rs", "docs/PRODUCT.md"), ["dawsu-hitsounding", "dawsu-test-support"]);
});

test("affectedPackages scopes the workbench and workspace architecture tests to their packages", () => {
  const packages = [...samplePackages, { name: "dawsu-ui-workbench", dir: "tests/ui-workbench", deps: [] }];
  for (const path of ["tests/ui-workbench/unit/main.rs", "tests/ui-workbench/src/main.rs", "tests/ui-workbench/assets/icon.png"]) {
    assert.deepEqual(affectedPackages([path], packages), ["dawsu-test-support", "dawsu-ui-workbench"]);
  }
  for (const path of ["tests/architecture/architecture.rs", "tests\\architecture\\busy_guard.rs"]) {
    assert.equal(isTestOnlyPath(path), true);
    assert.deepEqual(affectedPackages([path], packages), ["dawsu-test-support"]);
  }
});

test("affectedPackages tests everything when a change is not clearly inside one crate", () => {
  for (const path of [
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    ".cargo/config.toml",
    ".config/nextest.toml",
    "tests/fixtures/save-pack/a.osu",
    "assets/osu-defaults-cc-by-nc/a.wav",
    "native/vst3-host/host.cpp",
    "tools/make-demo-mapset.mjs",
    "crates/dawsu-audio/Cargo.toml",
    "crates/dawsu-audio/build.rs",
    "crates/dawsu-deleted/src/lib.rs",
    "tools/test-helper/mockup-template.html",
    "apps/gui/assets/fonts/Lato-Regular.ttf",
  ]) {
    assert.equal(affectedPackages(["apps/gui/src/roll.rs", path], samplePackages), null, path);
  }
  assert.equal(affectedPackages([], samplePackages), null);
  assert.equal(affectedPackages(["docs/README.md"], samplePackages), null);
});

test("a change to the files that make a release runs the structure tests, which read them", () => {
  for (const path of [
    "tools/package-release.ps1",
    "tools/package-linux.sh",
    "installer/approved-packs.sha256",
    ".github/workflows/release.yml",
    ".github/workflows/checks.yml",
  ]) {
    assert.equal(isRustAffectingPath(path), true, path);
    assert.deepEqual(affectedPackages([path], samplePackages), ["dawsu-test-support"], path);
  }
  assert.equal(affectedPackages(["installer/dawsu.iss"], samplePackages), null, "the updater's tests read it too");
  assert.equal(isRustAffectingPath(".github/workflows/label-helper-reports.yml"), false);
});

test("isTestOnlyPath accepts only Rust test files", () => {
  for (const path of ["tests/crates/a/x.rs", "tests/crates/a/unit/b.rs", "tests/ui-workbench/unit/x.rs", "tests/apps/gui/unit/smoke_tests/x.rs"]) {
    assert.equal(isTestOnlyPath(path), true, path);
  }
  for (const path of ["crates/a/src/lib.rs", "crates/a/src/latests.rs", "crates/a/src/osz_tests.rs", "tests/crates/a/x.osu", "crates/a/tests/x.rs", "tests/ui-workbench/src/main.rs", "tests/fixtures/x.rs", "crates/dawsu-test-support/src/lib.rs"]) {
    assert.equal(isTestOnlyPath(path), false, path);
  }
});

test("touchesTestHelper finds helper code by folder and by feature name", () => {
  const read = path => (path.endsWith("menus.rs") ? '#[cfg(feature = "test-helper")]' : "fn plain() {}");
  assert.equal(touchesTestHelper(["crates/dawsu-test-helper/src/cli.rs"], read), true);
  assert.equal(touchesTestHelper(["apps/gui/src/test_helper/panel.rs"], read), true);
  assert.equal(touchesTestHelper(["tests/apps/gui/unit/smoke_tests/test_helper_report.rs"], read), true);
  assert.equal(touchesTestHelper(["tests/apps/gui/unit/menus.rs"], read), true);
  assert.equal(touchesTestHelper(["tests/crates/dawsu-application/unit/menus.rs"], read), true);
  assert.equal(touchesTestHelper(["tests/crates/dawsu-test-helper/unit/cli.rs"], read), true);
  assert.equal(touchesTestHelper(["apps/gui/src/menus.rs"], read), true);
  assert.equal(touchesTestHelper(["apps/gui/src/roll.rs", "crates/dawsu-audio/src/lib.rs"], read), false);
  assert.equal(touchesTestHelper(["crates/dawsu-application/src/preferences.rs"], () => "pub struct HelperPreferences {"), true);
});

test("rustSteps keeps every step in full mode and narrows only the slow ones", () => {
  const commands = options => rustSteps({ nextest: true, ...options }).filter(step => !step.skip).map(step => step.args.join(" "));
  const helper = featureOnChecks({ nextest: true }).map(check => check.args.join(" "));
  const off = FEATURE_OFF_CHECKS.map(check => check.args.join(" "));
  const clippy = "clippy --workspace --all-targets --locked -- -D warnings";
  assert.deepEqual(commands({}), [clippy, "nextest run --workspace --locked --no-fail-fast", "build -p dawsu-native --profile test --locked", ...off, ...helper]);
  const affected = ["dawsu-application", "dawsu-native", "dawsu-test-support"];
  const structure = "nextest run -p dawsu-test-support --locked --no-fail-fast";
  const tests = "nextest run -p dawsu-application -p dawsu-native --locked --no-fail-fast";
  assert.deepEqual(commands({ affected, helperTouched: true }), [clippy, structure, tests, ...off, ...helper]);
  assert.deepEqual(commands({ affected, helperTouched: false }), [clippy, structure, tests, ...off, helper[0]]);
  assert.deepEqual(commands({ affected: ["dawsu-test-support"], helperTouched: false }), [clippy, structure, ...off, helper[0]]);
});

test("--auto stops after a failed format check, Clippy or structure test, and only then", () => {
  const step = (label, status) => ({ label, status, seconds: "1.0" });
  const [clippy, tests] = rustSteps({ nextest: true });
  const structure = rustSteps({ affected: ["dawsu-native", "dawsu-test-support"], nextest: true })[1];
  assert.equal(stopEarlyReason([step(structure.label, "FAIL")], true), "Structure tests failed: fix it and run again");
  assert.equal(stopEarlyReason([step(FMT_CHECK.label, "FAIL")], true), "Format check failed: fix it and run again");
  assert.equal(stopEarlyReason([step(FMT_CHECK.label, "PASS"), step(clippy.label, "FAIL")], true), "Clippy lints failed: fix it and run again");
  assert.equal(stopEarlyReason([step(clippy.label, "FAIL")], false), "", "without --auto every step runs");
  assert.equal(stopEarlyReason([step(clippy.label, "PASS"), step(tests.label, "FAIL")], true), "");
  assert.equal(stopEarlyReason([step("git status", "WARN")], true), "");
});

test("lastPassedCommit picks the newest commit of the branch that passed", () => {
  assert.equal(lastPassedCommit(["c", "b", "a"], new Set(["a", "b", "other-branch"])), "b");
  assert.equal(lastPassedCommit(["c"], new Set(["b"])), null);
  assert.equal(lastPassedCommit([], new Set(["b"])), null);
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
// links dawsu-test-helper; beta builds link reporting and developer builds add recording.
test("a default dawsu-native build never contains the GUI Test Helper", () => {
  const plain = cargoTree(["-e", "normal", "--prefix", "none"]);
  assert.doesNotMatch(plain, /dawsu-test-helper/);
  const beta = cargoTree(["-e", "normal", "--prefix", "none", "--features", "beta-helper"]);
  const combined = cargoTree(["-e", "normal", "--prefix", "none", "--features", "beta-helper,test-helper"]);
  assert.match(beta, /dawsu-test-helper/);
  const helper = cargoTree(["-e", "normal", "--prefix", "none", "--features", "test-helper"]);
  assert.match(helper, /dawsu-test-helper/, "positive control: the test-helper feature pulls in the crate");
  // The bug recorder's GIF writer (S4) is test-build only: `gif` and `color_quant` come in
  // through dawsu-test-helper's `image` features and never into a default build.
  for (const krate of ["gif", "color_quant"]) {
    const line = new RegExp(`^${krate} v`, "m");
    assert.doesNotMatch(beta, line);
    assert.match(combined, line);
    assert.doesNotMatch(plain, line, `${krate} in a default build`);
    assert.match(helper, line, `positive control: the test-helper feature pulls in ${krate}`);
  }
});

// What cargo would compile for a test run: one key per unit (crate, features, profile and everything
// below it). Builds nothing. The build plan is an unstable option, hence RUSTC_BOOTSTRAP.
function buildPlan(args) {
  const res = spawnSync("cargo", ["test", "--no-run", "--locked", "--unit-graph", "-Z", "unstable-options", ...args], {
    cwd: repoRoot,
    encoding: "utf8",
    maxBuffer: 256 * 1024 * 1024,
    env: { ...process.env, RUSTC_BOOTSTRAP: "1" },
  });
  assert.equal(res.status, 0, `cargo test --unit-graph failed (exit ${res.status}): ${res.stderr}`);
  const { units } = JSON.parse(res.stdout);
  const keys = [];
  const key = index => {
    const { pkg_id, target, mode, features, profile, dependencies } = units[index];
    return (keys[index] ??= createHash("sha256")
      .update(JSON.stringify([pkg_id, target.name, target.kind, mode, features, profile, dependencies.map(dep => key(dep.index)).sort()]))
      .digest("hex"));
  };
  return units.map((unit, index) => ({ ...unit, key: key(index), below: unit.dependencies.map(dep => key(dep.index)) }));
}

// Cargo picks the features of shared crates from the crates a command names. One feature more or less,
// and `-p dawsu-application` builds its own copy of about 100 crates next to the copies the whole
// workspace already has. Agents work on Windows, so only the Windows features are kept in step.
test("a test run of the big crates uses the builds of the whole workspace", { skip: process.platform !== "win32" && "needs Windows" }, () => {
  const workspace = new Set(buildPlan(["--workspace"]).map(unit => unit.key));
  assert.ok(workspace.size > 100, `positive control: the workspace plan has ${workspace.size} units`);
  for (const crates of [["dawsu-application"], ["dawsu-native"], ["dawsu-application", "dawsu-native"]]) {
    const own = buildPlan(crates.flatMap(name => ["-p", name])).filter(unit => !workspace.has(unit.key));
    const causes = own.filter(unit => unit.below.every(key => workspace.has(key))).map(unit => `${unit.pkg_id.split(/[/\\]/).at(-1)} [${unit.features.join(", ")}]`);
    assert.equal(own.length, 0, `-p ${crates.join(" -p ")} builds its own copy of ${own.length} units. Compare \`cargo tree -e features\` ` +
      `with --workspace for these and name the missing features under [dev-dependencies] of that crate:\n${causes.join("\n")}`);
  }
});

// GUI Test Helper (plan 2026-12-11-gui-test-helper, 3.6, S5): tools/make-test-build.ps1 appends to
// builds.json only after the build and the copy both worked, refuses the inspection feature and
// a target folder inside <repo>\target. A fake cargo stands in for the real one: it records each
// call and fails, so no real build runs.
const hasPwsh = process.platform === "win32" && spawnSync("pwsh", ["-NoProfile", "-Command", "exit 0"]).status === 0;

// With `nativeExe` (bytes), the fake cargo "builds" fine and the release folder already holds that
// dawsu-native.exe and a dawsu-helper.exe that is not a real program.
function makeTestBuild(extraArgs, targetDir, { nativeExe, history = 0, lastNumber } = {}) {
  const dir = mkdtempSync(join(tmpdir(), "dawsu-make-test-build-"));
  const cargo = join(dir, "fake-cargo.cmd");
  writeFileSync(cargo, `@echo [%DAWSU_TEST_BUILD_NUMBER%] %* >> "%~dp0cargo-calls.txt"\r\n@exit /b ${nativeExe ? 0 : 1}\r\n`);
  const data = join(dir, "data");
  const counter = join(data, "build-number.txt");
  if (history || lastNumber !== undefined) mkdirSync(data);
  if (history) writeFileSync(join(data, "builds.json"), JSON.stringify({ builds: Array(history).fill({}) }));
  if (lastNumber !== undefined) writeFileSync(counter, String(lastNumber));
  const out = join(dir, "out");
  const target = targetDir ?? join(dir, "target");
  if (nativeExe) {
    // make-test-build.ps1 builds with `--profile testbuild`, so cargo writes to <target>\testbuild.
    mkdirSync(join(target, "testbuild"), { recursive: true });
    writeFileSync(join(target, "testbuild", "dawsu-native.exe"), nativeExe);
    writeFileSync(join(target, "testbuild", "dawsu-helper.exe"), "not a program\r\n");
  }
  const args = ["-NoProfile", "-File", join(repoRoot, "tools", "make-test-build.ps1"), "-Repo", repoRoot, "-RunsDir", join(dir, "runs"),
    "-DataDir", data, "-OutDir", out, "-TargetDir", target, "-Cargo", cargo, ...extraArgs];
  const res = spawnSync("pwsh", args, { encoding: "utf8" });
  const result = {
    status: res.status,
    output: `${res.stdout}\n${res.stderr}`,
    cargoCalled: existsSync(join(dir, "cargo-calls.txt")),
    cargoCalls: existsSync(join(dir, "cargo-calls.txt")) ? readFileSync(join(dir, "cargo-calls.txt"), "utf8").trim().split(/\r?\n/) : [],
    buildsJson: existsSync(join(data, "builds.json")),
    number: existsSync(counter) ? readFileSync(counter, "utf8").trim() : undefined,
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
  assert.match(run.cargoCalls[0], /^\[1\] build -p dawsu-native/);
  assert.equal(run.number, undefined, "a failed compile does not use a number");
  assert.ok(!run.buildsJson && !run.checklistJson, "no list and no builds.json after a failed build");
  assert.ok(!run.copied, "nothing copied after a failed build");
});

test("make-test-build.ps1 numbers the app independently of the checklist history", { skip: !hasPwsh && "needs Windows and pwsh" }, () => {
  // The fake CLI fails after the application has been copied. That exe must keep its own number.
  const nativeExe = fakeExe(true);
  const first = makeTestBuild([], undefined, { nativeExe, history: 24 });
  assert.match(first.cargoCalls[0], /^\[25\] build -p dawsu-native/);
  assert.equal(first.number, "25", first.output);
  const next = makeTestBuild([], undefined, { nativeExe, history: 24, lastNumber: 25 });
  assert.match(next.cargoCalls[0], /^\[26\] build -p dawsu-native/);
  assert.equal(next.number, "26", next.output);
  const checklist = makeTestBuild(["-ChecklistOnly"], undefined, { nativeExe, lastNumber: 26 });
  assert.equal(checklist.number, "26");
  const corrupt = makeTestBuild([], undefined, { nativeExe, lastNumber: "?" });
  assert.ok(!corrupt.cargoCalled && !corrupt.copied, "never reset a damaged counter and reuse numbers");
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

// GUI Test Helper (plan 2026-12-11-gui-test-helper, 3.9 items 4-5, S8): a test build of the editor
// carries a marker. Every release package script and release.yml refuse an exe that holds it, also
// with -SkipBuild, and make-test-build.ps1 checks the test exe has it. The marker comes from the
// Rust source, so a typo in one scan cannot pass unseen.
const MARKER_SOURCE = join(repoRoot, "crates", "dawsu-test-helper", "src", "marker.rs");
const PACKAGE_REFUSAL = /is a test build \(DAWSU_TEST_HELPER_MARKER found\)/;

function testBuildMarker() {
  const source = readFileSync(MARKER_SOURCE, "utf8");
  const found = source.match(/static DAWSU_TEST_HELPER_MARKER: \[u8; (\d+)\] = \*b"([^"]+)";/);
  assert.ok(found, `no DAWSU_TEST_HELPER_MARKER byte string in ${MARKER_SOURCE}`);
  assert.equal(Number(found[1]), found[2].length, "array length matches the bytes");
  return found[2];
}

// An "exe" with bytes that are not valid UTF-8 around the marker, as in a real binary.
function fakeExe(withMarker) {
  const parts = [Buffer.from([0x4d, 0x5a, 0x90, 0x00]), Buffer.alloc(4096, 0xcc), Buffer.from([0xff, 0xfe, 0x00])];
  if (withMarker) parts.push(Buffer.from(testBuildMarker(), "ascii"));
  parts.push(Buffer.from([0x00, 0xff]), Buffer.alloc(4096, 0x00));
  return Buffer.concat(parts);
}

test("every release scan and the test-build check look for the marker the app carries", () => {
  const marker = testBuildMarker();
  // The only name architecture.rs allows in release paths (they must never name the feature).
  assert.equal(marker, "DAWSU_TEST_HELPER_MARKER");
  for (const file of ["tools/package-release.ps1", "tools/package-linux.sh", "tools/package-macos.sh", "tools/make-test-build.ps1"]) {
    assert.ok(readFileSync(join(repoRoot, file), "utf8").includes(marker), `${file} does not look for ${marker}`);
  }
  const script = readFileSync(join(repoRoot, "tools/package-release.ps1"), "utf8");
  assert.match(script, /& cargo @cargoArgs[\s\S]*if \(Test-TestBuildMarker \$AppExe\)[\s\S]*Copy-Item \$AppExe/);
});

const windowsShells = process.platform === "win32"
  ? ["pwsh", "powershell"].filter(shell => spawnSync(shell, ["-NoProfile", "-Command", "exit 0"]).status === 0)
  : [];

// pwsh 7 wraps an error message over several "     | " lines; join them back into one.
function unwrapErrorView(text) {
  return stripVTControlCharacters(text).replace(/\r?\n\s*\|[ \t]*/g, " ").replace(/[ \t]+/g, " ");
}

test("the test-build refusal survives colored PowerShell continuation lines", () => {
  const wrapped = "it is a\x1b[0m\r\n\x1b[36;1m   | \x1b[31;1mtest build (DAWSU_TEST_HELPER_MARKER found)\x1b[0m";
  assert.match(unwrapErrorView(wrapped), PACKAGE_REFUSAL);
});

test("Windows release selects public feedback only for a validated beta", { skip: !windowsShells.includes("pwsh") }, () => {
  const yaml = readFileSync(join(repoRoot, ".github/workflows/release.yml"), "utf8").replace(/\r/g, "");
  const step = yaml.match(/^          \$ver = \$env:INPUT_VERSION[\s\S]*?^          \.\/tools\/package-release\.ps1 .*$/m)?.[0];
  assert.ok(step);
  assert.doesNotMatch(step, /-SkipBuild/);
  const dir = mkdtempSync(join(tmpdir(), "dawsu-release-channel-"));
  try {
    mkdirSync(join(dir, "tools"));
    writeFileSync(join(dir, "tools/package-release.ps1"), '[CmdletBinding()]param([string]$Version,[switch]$BetaHelper,[switch]$RequireVst3Host,[switch]$SkipInstaller)\nif (!$SkipInstaller -or !$RequireVst3Host -or $env:FAIL_PACKAGE) { throw "package failed" }\n"$Version $BetaHelper $RequireVst3Host"');
    for (const [tag, input, expected, event = tag && !input ? "push" : "workflow_dispatch", fail = false] of [
      ["v2.1.0-beta.1", "", "2.1.0-beta.1 True True"],
      ["", "2.1.0-beta.2", "2.1.0-beta.2 True True"],
      ["v2.1.0", "", "2.1.0 False True"], ["", "2.1.0", "2.1.0 False True"],
      ["v2.1.0-alpha.1", "", "2.1.0-alpha.1 False True"],
      ["v2.1.0", "", undefined, "push", true],
      ["", "2.1.0-alpha.1", "2.1.0-alpha.1 False True"],
      ["v2.1.0-beta.1", "", undefined, "workflow_dispatch"], ["2.1.0-beta.1", ""],
      ["v2.1.0-beta.1", "2.1.0"], ["", ""], ["", "2.1.0-beta.x"], ["v2.1.0-beta.01", ""],
    ]) {
      const result = spawnSync("pwsh", ["-NoProfile", "-Command", step], {
        cwd: dir, encoding: "utf8",
        env: { ...process.env, FAIL_PACKAGE: fail ? "1" : "", GITHUB_EVENT_NAME: event, INPUT_VERSION: input, REF_TYPE: tag ? "tag" : "branch", REF_NAME: tag || "main" },
      });
      if (expected) {
        assert.equal(result.status, 0, result.stderr);
        assert.equal(result.stdout.trim().split(/\r?\n/).at(-1), expected);
      } else {
        assert.notEqual(result.status, 0);
        assert.equal(result.stdout.trim(), "");
      }
    }
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("approved packs require an exact tree, safe paths and pinned hashes", { skip: !windowsShells.includes("pwsh") }, () => {
  const dir = realpathSync.native(mkdtempSync(join(tmpdir(), "dawsu-pack-policy-")));
  try {
    mkdirSync(join(dir, "tools"));
    mkdirSync(join(dir, "installer"));
    const root = join(dir, "packs");
    const manifest = join(dir, "installer/approved-packs.sha256");
    const helper = readFileSync(join(repoRoot, "tools/approved-packs.ps1"), "utf8");
    // Keep the production path list, replacing all audio and credits with dummy bytes.
    const reviewed = readFileSync(join(repoRoot, "installer/approved-packs.sha256"));
    assert.equal(sha256(reviewed), packDigest);
    const lines = reviewed.toString().trimEnd().split(/\r?\n/).map(line => line.replace(/^[a-f0-9]{64}/, sha256("dummy")));
    for (const line of lines) {
      const file = join(root, line.split("  approved-packs/")[1]);
      mkdirSync(dirname(file), { recursive: true });
      writeFileSync(file, "dummy");
    }
    function pin(rows) {
      const bytes = rows.join("\n");
      writeFileSync(manifest, bytes);
      writeFileSync(join(dir, "tools/approved-packs.ps1"), helper.replace(packDigest, sha256(bytes)));
    }
    function check(error) {
      const result = spawnSync("pwsh", ["-NoProfile", "-Command",
        "$ErrorActionPreference='Stop'; . ./tools/approved-packs.ps1; Get-ApprovedPackDefines ./packs"],
        { cwd: dir, encoding: "utf8" });
      if (error) {
        assert.notEqual(result.status, 0);
        assert.match(unwrapErrorView(result.stderr), error);
      } else {
        assert.equal(result.status, 0, result.stderr);
        assert.deepEqual(result.stdout.trim().split(/\r?\n/), ["/DDrumsDir=" + join(root, "Drums"), "/DHitsoundsDir=" + join(root, "Hitsounds")]);
      }
    }
    pin(lines);
    check();
    writeFileSync(manifest, "changed");
    check(/Unapproved manifest/);
    pin([lines[1], ...lines.slice(1)]);
    check(/duplicate pack path/);
    pin([lines[0].replace("Drums/", "Drums/../"), ...lines.slice(1)]);
    check(/Unsafe/);
    pin([lines[0].replace("approved-packs/", ""), ...lines.slice(1)]);
    check(/Invalid manifest/);
    pin(lines.slice(1));
    check(/Incomplete/);
    pin(lines);
    symlinkSync(join(dir, "installer"), join(root, "link"), "junction");
    check(/Excluded pack entry/);
    rmSync(join(root, "link"));
    const extra = join(root, "Drums/extra.wav");
    writeFileSync(extra, "dummy");
    check(/Unexpected pack file/);
    rmSync(extra);
    const credit = join(root, "Drums/CREDITS.md");
    writeFileSync(credit, "changed");
    check(/Altered pack file/);
    rmSync(credit);
    check(/Missing approved/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

// Runs a copy of package-release.ps1 in a scratch repo whose target\release holds `exeBytes`, for
// local -SkipBuild checks. Nothing is written in the real repo.
function packageRelease(shell, exeBytes, packName, extra = [], build = false) {
  const dir = mkdtempSync(join(tmpdir(), "dawsu-package-release-"));
  for (const rel of ["tools/package-release.ps1", "tools/approved-packs.ps1", "installer/approved-packs.sha256", "tools/semver-pe.ps1", "Cargo.toml", "apps/gui/Cargo.toml", "LICENSE", "README.md", "PRIVACY.md", "THIRD-PARTY-NOTICES.md"]) {
    mkdirSync(dirname(join(dir, rel)), { recursive: true });
    cpSync(join(repoRoot, rel), join(dir, rel));
  }
  mkdirSync(join(dir, "target", "release"), { recursive: true });
  writeFileSync(join(dir, "target", "release", "dawsu-native.exe"), exeBytes);
  // No CARGO_TARGET_DIR, so the script reads <scratch repo>\target. No PSModulePath either: one
  // inherited from pwsh 7 hides Windows PowerShell 5.1's own modules (Get-FileHash).
  const env = Object.fromEntries(
    Object.entries(process.env).filter(([key]) => !["CARGO_TARGET_DIR", "PSMODULEPATH"].includes(key.toUpperCase()))
  );
  if (build) {
    writeFileSync(join(dir, "target/release/dawsu_vst3_host.exe"), "dummy host");
    // Exercise the real package script without compiling. A successful fake build leaves
    // the planted binary in place so the post-build marker scan must still reject it.
    writeFileSync(join(dir, "apps/gui/Cargo.toml"), 'version = "2.1.0-beta.1"\n');
    writeFileSync(join(dir, "cargo.cmd"), [
      "@echo off", "echo invoked %*", "if defined DAWSU_GITHUB_CLIENT_ID exit /b 41",
      "if defined DAWSU_REPORT_RELAY exit /b 42", "exit /b 0", "",
    ].join("\r\n"));
    const key = Object.keys(env).find(name => name.toUpperCase() === "PATH");
    env[key] = dir + ";" + env[key];
    env.DAWSU_GITHUB_CLIENT_ID = "fixture";
    env.DAWSU_REPORT_RELAY = "fixture";
  }
  const options = packName ? ["-ApprovedPacksDir", join(dir, "packs")] : ["-SkipInstaller"];
  if (packName) {
    const drums = join(dir, "packs", "Drums");
    mkdirSync(drums, { recursive: true });
    writeFileSync(join(drums, packName), "test");
  }
  const res = spawnSync(shell, ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", join(dir, "tools", "package-release.ps1"), ...(build ? [] : ["-SkipBuild"]), ...options, ...extra], {
    cwd: dir, env,
    encoding: "utf8",
  });
  const releaseDir = join(dir, "dist", "release");
  const result = {
    status: res.status,
    output: unwrapErrorView(`${res.stdout}\n${res.stderr}`),
    staged: existsSync(join(dir, "dist", "stage")),
    zipped: existsSync(releaseDir) && readdirSync(releaseDir).some(name => name.endsWith("-portable.zip")),
  };
  rmSync(dir, { recursive: true, force: true });
  return result;
}

for (const shell of windowsShells) {
  test(`portable CI validates a flat archive with the required host (${shell})`, () => {
    const portable = packageRelease(shell, fakeExe(false), undefined, ["-RequireVst3Host", "-BetaHelper"], true);
    assert.equal(portable.status, 0, portable.output);
    assert.ok(portable.zipped);
    const missing = packageRelease(shell, fakeExe(false), undefined, ["-RequireVst3Host"]);
    assert.notEqual(missing.status, 0);
    assert.match(missing.output, /dawsu_vst3_host.exe not found/);
    assert.ok(!missing.zipped);
  });
  test(`release Setup rejects incomplete switches and stale output before build (${shell})`, () => {
    const flags = ["-RequireApprovedPacks", "-Version", "2.1.0-beta.1", "-BetaHelper", "-OutputDir", "target"];
    for (const [extra, expected] of [
      [flags, /Release Setup requires explicit/],
      [[...flags, "-RequireVst3Host"], /empty output directory/],
      [[...flags, "-RequireVst3Host", "-Profile", "debug"], /Release Setup requires explicit/],
      [[...flags.filter(arg => arg !== "-BetaHelper"), "-RequireVst3Host"], /requires -BetaHelper/],
    ]) {
      const result = packageRelease(shell, fakeExe(false), "GGD.wav", extra, true);
      assert.notEqual(result.status, 0, result.output);
      assert.match(result.output, expected);
      assert.doesNotMatch(result.output, /invoked build/);
      assert.ok(!result.staged && !result.zipped);
    }
  });
  test(`fresh beta builds clear sending credentials and scan the result (${shell})`, () => {
    const marked = packageRelease(shell, fakeExe(true), undefined, ["-BetaHelper", "-Version", "2.1.0-beta.1"], true);
    assert.notEqual(marked.status, 0);
    assert.match(marked.output, /invoked build -p dawsu-native --locked --release --features beta-helper/);
    assert.match(marked.output, PACKAGE_REFUSAL);
    assert.ok(!marked.staged && !marked.zipped);
    const conflict = packageRelease(shell, fakeExe(false), undefined, ["-BetaHelper", "-Version", "2.1.0"], true);
    assert.notEqual(conflict.status, 0);
    assert.match(conflict.output, /Version mismatch/);
    assert.doesNotMatch(conflict.output, /invoked build/);
    assert.ok(!conflict.staged && !conflict.zipped);
  });
  test(`beta cannot reuse a stale marker-free executable (${shell})`, () => {
    const stale = packageRelease(shell, fakeExe(false), undefined, ["-BetaHelper"]);
    assert.notEqual(stale.status, 0);
    assert.match(stale.output, /BetaHelper cannot be combined with -SkipBuild/);
    assert.ok(!stale.staged && !stale.zipped);
  });
  test(`package-release.ps1 rejects excluded audio before staging (${shell})`, () => {
    const rejected = packageRelease(shell, fakeExe(false), "GGD kick.wav");
    assert.notEqual(rejected.status, 0, rejected.output);
    assert.match(rejected.output, /Excluded pack entry/);
    assert.ok(!rejected.staged && !rejected.zipped);
  });
  test(`package-release.ps1 -SkipBuild refuses a test-build exe in target\\release (${shell})`, () => {
    const marked = packageRelease(shell, fakeExe(true));
    assert.notEqual(marked.status, 0, marked.output);
    assert.match(marked.output, PACKAGE_REFUSAL);
    assert.ok(!marked.staged && !marked.zipped, "refused before anything is staged or zipped");
    const plain = packageRelease(shell, fakeExe(false));
    assert.equal(plain.status, 0, `positive control: a release exe packages fine\n${plain.output}`);
    assert.ok(plain.zipped, "positive control: the portable zip is made");
  });
}
if (windowsShells.length === 0) {
  test("package-release.ps1 -SkipBuild refuses a test-build exe in target\\release", { skip: "needs Windows and PowerShell" }, () => {});
}

// Git's bash on Windows (the bash in System32 is WSL's).
function findBash() {
  if (process.platform !== "win32") return spawnSync("bash", ["-c", "exit 0"]).status === 0 ? "bash" : null;
  const roots = [process.env.ProgramFiles, process.env["ProgramFiles(x86)"]].filter(Boolean);
  return roots.map(root => join(root, "Git", "bin", "bash.exe")).find(path => existsSync(path)) ?? null;
}
const bash = findBash();

function packageUnix(script, exeBytes) {
  const dir = mkdtempSync(join(tmpdir(), "dawsu-package-unix-"));
  const binary = join(dir, "dawsu-native");
  writeFileSync(binary, exeBytes);
  const out = join(dir, "out");
  // Git's bash wants /c/... paths: GNU tar reads "C:/..." as a remote host.
  const slash = path => path.replace(/^([A-Za-z]):[\\/]/, (_, drive) => `/${drive.toLowerCase()}/`).replaceAll("\\", "/");
  const res = spawnSync(bash, [slash(join(repoRoot, "tools", script)), "--binary", slash(binary), "--out-dir", slash(out), "--arch", "x64"], {
    encoding: "utf8",
  });
  const result = {
    status: res.status,
    output: `${res.stdout}\n${res.stderr}`,
    outMade: existsSync(out),
    archived: existsSync(out) && readdirSync(out).some(name => name.endsWith(".tar.gz")),
  };
  rmSync(dir, { recursive: true, force: true });
  return result;
}

for (const script of ["package-linux.sh", "package-macos.sh"]) {
  test(`${script} refuses a test-build binary`, { skip: !bash && "needs bash" }, () => {
    const marked = packageUnix(script, fakeExe(true));
    assert.notEqual(marked.status, 0, marked.output);
    assert.match(marked.output, PACKAGE_REFUSAL);
    assert.ok(!marked.outMade, "refused before the output folder is made");
    // Positive control: a release binary gets past the scan. The macOS script needs sips and the
    // Linux one GNU tar after it, so only the Linux script runs to the end off macOS.
    const plain = packageUnix(script, fakeExe(false));
    assert.doesNotMatch(plain.output, PACKAGE_REFUSAL);
    if (script === "package-linux.sh" && process.platform !== "darwin") {
      assert.equal(plain.status, 0, plain.output);
      assert.ok(plain.archived, "positive control: the Linux archive is made");
    }
  });
}

test("Linux release selects public feedback only for a beta", { skip: !bash && "needs bash" }, () => {
  const step = linuxRelease.match(/^          ver="\$\{INPUT_VERSION#v\}"\n[\s\S]*?^          bash tools\/package-linux\.sh .*$/m)?.[0];
  assert.ok(step);
  const dir = mkdtempSync(join(tmpdir(), "dawsu-linux-channel-"));
  try {
    mkdirSync(join(dir, "tools"));
    writeFileSync(join(dir, "tools", "package-linux.sh"), 'echo "pack $*"\n');
    const stubs = 'git() { echo abc123; }; cargo() { echo "cargo $* at $DAWSU_BUILD_COMMIT"; [ -z "$FAIL_BUILD" ]; }\n';
    for (const [input, refType, refName, version, beta, fail, suffix = ""] of [
      ["", "tag", "v2.5.0-beta.2", "2.5.0-beta.2", true, false, "-pipewire"],
      ["", "tag", "v2.5.0", "2.5.0", false, false, "-pipewire"],
      ["2.5.0-beta.1", "branch", "main", "2.5.0-beta.1", true],
      ["v2.5.0-beta.1", "branch", "main", "2.5.0-beta.1", true],
      ["", "tag", "v2.5.0-beta.2", "2.5.0-beta.2", true],
      ["", "tag", "v2.5.0", "2.5.0", false],
      ["2.5.0", "tag", "v2.5.0", "2.5.0", false],
      ["2.5.0-alpha.1", "branch", "main", "2.5.0-alpha.1", false],
      ["2.5.0", "branch", "main", "2.5.0", false, true],
    ]) {
      const run = spawnSync(bash, ["--noprofile", "--norc", "-eo", "pipefail", "-c", stubs + step], {
        cwd: dir, encoding: "utf8",
        env: { ...process.env, INPUT_VERSION: input, REF_TYPE: refType, REF_NAME: refName, FAIL_BUILD: fail ? "1" : "", LINUX_SUFFIX: suffix },
      });
      const build = `cargo build --release -p dawsu-native --locked${beta ? " --features beta-helper" : ""}${suffix ? " --features pipewire" : ""} at abc123`;
      assert.deepEqual(run.stdout.trim().split(/\r?\n/), fail ? [build] : [build, `pack --version ${version} --arch x64`], run.stderr);
      assert.equal(run.status === 0, !fail, run.stderr);
    }
    const conflict = spawnSync(bash, ["--noprofile", "--norc", "-eo", "pipefail", "-c", stubs + step], {
      cwd: dir, encoding: "utf8", env: { ...process.env, INPUT_VERSION: "2.4.0", REF_TYPE: "tag", REF_NAME: "v2.5.0" },
    });
    assert.deepEqual([conflict.status, conflict.stdout], [1, ""], "a tag and another typed version");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("make-test-build.ps1 stops before the copy when the app has no test-build marker", { skip: !hasPwsh && "needs Windows and pwsh" }, () => {
  const plain = makeTestBuild([], undefined, { nativeExe: fakeExe(false) });
  assert.notEqual(plain.status, 0, plain.output);
  assert.match(plain.output, /has no test-build marker/);
  assert.equal(plain.number, undefined);
  assert.equal(plain.cargoCalls.length, 2, `both builds ran first\n${plain.cargoCalls.join("\n")}`);
  assert.ok(!plain.copied && !plain.buildsJson && !plain.checklistJson, "nothing copied, no list, no builds.json");
  // Positive control: a marked exe gets past the check and is copied (the fake dawsu-helper.exe then fails).
  const marked = makeTestBuild([], undefined, { nativeExe: fakeExe(true) });
  assert.doesNotMatch(marked.output, /has no test-build marker/);
  assert.ok(marked.copied, `positive control: a marked exe is copied\n${marked.output}`);
});
