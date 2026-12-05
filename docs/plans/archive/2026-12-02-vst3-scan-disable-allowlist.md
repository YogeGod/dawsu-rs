# Plan: VST3 Plugin Scan Disable / Allowlist

Status: **archived unbuilt.** It was never approved or implemented: no `disabled_vst3_paths` exists in the code. The crash/timeout blacklist (`crates/dawsu-audio-instruments/src/scanner.rs`) is the only scan filter. It had been revised after 2 independent `/plan-review` passes (0 Critical remaining).

Base branch: `t3/vst3-scan-disable-allowlist` at `origin/main` (`cd18589`, post-PR #189).

## 1. Goal and non-goals

**Goal.** Let users choose which installed `.vst3` bundles are scanned before `dawsu-vst3-host` or `moduleinfo.json` probing ever touches them, in one small, focused PR:

1. Persist `disabled_vst3_paths` (normalized `.vst3` bundle paths, `#[serde(default)]`) in `preferences.json` via `dawsu_foundation::safe_write`.
2. Add a small new submodule in `crates/dawsu-audio-instruments` (without growing `scanner.rs`) that lists `.vst3` bundles on disk without probing DLLs and filters out disabled paths *before* binary resolution, blacklist fingerprinting, `moduleinfo.json` parsing, or sidecar `dawsu-vst3-host --scan` spawning.
3. Add thin `dawsu-application` wiring in a new submodule `vst3_allowlist.rs`—shrinking `vst3.rs`, `async_jobs.rs`, and `app_save_io.rs` below their architecture baselines, with zero new raw `pub` fields on `Application`—to discover bundles off-thread, toggle individual or bulk bundles, retain the last scan outcome across panels/reopens, and pass the skip list into all scan entry points.
4. Add a compact, searchable `.vst3` bundle list with checkboxes, **Enable all / Disable all** buttons (switching to **Enable matching / Disable matching** when filtered), and a quick **Disable** button on plugins that failed or timed out in the native Preferences `MIDI Input & VST3` tab—keeping all filesystem discovery, canonicalization, and 4 MiB error truncation off/O(1) on the 60 Hz UI thread.
5. Add unit tests proving disabled bundles are never probed and preferences round-trip cleanly, plus an `egui_kittest` check for toggling plugins and re-scanning after quick-Disable, then pass `node tools/verify-handoff.mjs --auto` and the manual `dawsu-native` UI checklist.

**Non-goals.**

- Filtering live/already-loaded VST3 sessions or blocking manual `Browse…` loads of a `.vst3` file in `drum_vst.rs`.
- Changing `prefs::scan_summary(plugins, instruments, skipped)` formatting (tested verbatim against `apps/native/src/cases/scan-summary.json`).
- Redesigning `DrumVstWindow` (`apps/native/src/drum_vst.rs`), `drums.rs`, `drum_detect.rs`, or `roll.rs` UIs beyond their existing `app.spawn_vst3_scan(false)` calls automatically honoring `disabled_vst3_paths`.
- Adding any new third-party crate dependencies.

## 2. Current state

- **Preferences (`crates/dawsu-application/src/lib.rs`, `crates/dawsu-application/src/preferences.rs`, `crates/dawsu-application/src/app_save_io.rs`):**
  - `Preferences` is defined in `crates/dawsu-application/src/lib.rs:184-258` with `#[serde(default)]` and `Default` at `:312-357`.
  - Startup loading and normalization live in `Application::with_data_root` (`crates/dawsu-application/src/lib.rs:681-715`) calling `preferences::load` (`crates/dawsu-application/src/preferences.rs:6-21`).
  - Persistence uses `Application::save_preferences` (`crates/dawsu-application/src/app_save_io.rs:434-451`), which bumps `view_revision` (even when `persist_preferences == false`) and writes `preferences.json` atomically via `dawsu_foundation::safe_write::write_new`.
- **Discovery & scanning (`crates/dawsu-audio-instruments/src/scanner.rs`, `crates/dawsu-application/src/vst3.rs`, `crates/dawsu-application/src/async_jobs.rs`):**
  - `scanner.rs` (707 non-test LOC, hard cap 800) implements disk-only discovery via `discover_vst3_paths_in` (`scanner.rs:534-542`) and sorted/disambiguated listing via `list_installed_vst3_in` (`scanner.rs:482-522`, returning `InstalledVst3 { label, path }`).
  - `vst3.rs` (baseline 1,352, ceiling 1,377 in `crates/dawsu-application/tests/architecture.rs:56`) runs the scan loop in `scan_dirs_with_blacklist` (`vst3.rs:1155-1225`).
  - `scanner.rs:14,630-645,700-703` captures up to `MAX_PIPE_CAPTURE_BYTES = 4 MiB` of stderr verbatim into `ScanError::HostExited` -> `ScanSkip.reason` / `BlacklistEntry.reason`.
  - `async_jobs.rs` (baseline 862, ceiling 887) hosts `spawn_vst3_scan`, `take_vst3_scan_result`, and `poll_vst3_scan` (`async_jobs.rs:144-183`). `app_save_io.rs` (baseline 3,296, ceiling 3,321) hosts sync `scan_vst3_plugins` and `retry_blocked_vst3_plugins` (`app_save_io.rs:922-935`).
  - `drums::instrument_slot` (`apps/native/src/drums.rs:320-322`) calls `poll_scan` -> `app.poll_vst3_scan()` whenever its popup opens (even if `!state.scanning`), which consumes `async_jobs.vst3_scan_result` and surfaces any `Err` via `app.set_error`.
  - `Application::set_drum_vst_search_dirs` (`app_drum_vst.rs:518-521`) updates `self.vst3.set_search_dirs(dirs)`.
- **Native Preferences UI & smoke harness (`apps/native/src/prefs.rs`, `apps/native/src/main.rs`, `apps/native/src/smoke_tests.rs`):**
  - `prefs.rs` (baseline 1,013, ceiling 1,038) renders `midi_and_vst3` (`prefs.rs:785-939`) inside `prefs-body` (`max_height <= 476 px`) and already has a MIDI `"Refresh"` button at `prefs.rs:792`.
  - `Native::draw_ui` calls `self.app.poll()` (`main.rs:627`) and requests 16 ms repaints while `self.app.has_active_background_jobs()` is true (`main.rs:1568-1572`).
  - `apps/native/tests/architecture.rs:36-63` forbids any reference to `dawsu_audio_instruments` in `apps/native/src/*.rs`.
  - `smoke_tests::build_harness` (`smoke_tests.rs:17-18`) uses `Application::headless_with_projects`, which sets `persist_preferences = false` (`lib.rs:723`) and defaults `Vst3Manager` to `default_vst3_dirs()` (`lib.rs:844`).

## 3. Design

```mermaid
flowchart TD
  PrefFile["preferences.json<br/>disabled_vst3_paths: BTreeSet&lt;String&gt;<br/>(safe_write)"]
  InstAllow["dawsu-audio-instruments::allowlist<br/>normalize_vst3_str / normalize_vst3_path /<br/>discover_vst3_bundles_in / partition_enabled_vst3_paths"]
  AppAllow["dawsu-application::vst3_allowlist<br/>Vst3DiscoverySlot (async worker + gen + try_take_channel)<br/>toggle / bulk enable-disable / sync & async scan orchestration"]
  Scan["Vst3Manager::last_scan_report +<br/>AsyncJobsState::last_vst3_scan_error"]
  NativeUI["apps/native/src/vst3_prefs.rs<br/>Zero-I/O searchable checklist + Enable/Disable all +<br/>Bounded O(limit) failed/blocked quick Disable"]

  PrefFile <--> AppAllow
  InstAllow --> AppAllow
  AppAllow --> Scan
  AppAllow <--> NativeUI
  Scan --> NativeUI
```

### 3.1 `crates/dawsu-audio-instruments/src/allowlist.rs` (new, ~170 non-test LOC)

Touch zero lines of `scanner.rs`. Export via `pub mod allowlist;` and `pub use allowlist::{...};` in `crates/dawsu-audio-instruments/src/lib.rs`.

- **`DiscoveredVst3Bundle`:**
  ```rust
  #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
  pub struct DiscoveredVst3Bundle {
      pub label: String,
      pub path: PathBuf,
      /// Canonicalized (with lexical fallback) normalized path computed on the discovery worker.
      pub normalized_path: String,
      /// Pure lexical normalized path computed in-memory for alias matching and cleanup.
      pub lexical_path: String,
  }
  ```
- **Path normalization (single source of truth, cross-platform stack-based lexical normalizer):**
  - Internal `normalize_vst3_str(raw: &str, windows_rules: bool) -> String` wrapped by `pub fn normalize_vst3_path_lexical(path: &Path) -> String` (passing `cfg!(windows)`):
    - Return `""` if `raw.trim().is_empty()` (never `.trim()` non-empty paths).
    - **When `windows_rules == false` (Unix):**
      - Recognize ONLY POSIX root `/` (collapsing repeated leading `/`, e.g. `//Library/Audio/...` -> `/Library/Audio/...`).
      - Split strictly on `/` (never `\`). Skip empty and `.` segments; pop previous normal segment on `..` without crossing root `/` (keep leading `..` only for relative paths).
      - Drop trailing `/` except bare `"/"`. Preserve case.
    - **When `windows_rules == true` (Windows):**
      - Split separators are both `/` and `\`.
      - Recognize root prefixes cleanly (ASCII byte checks before any slicing; bounds-safe handling of incomplete/malformed inputs with zero panics):
        - Verbatim UNC (`\\?\UNC\` / `//?/UNC/`, case-insensitive `UNC`): take up to 2 non-empty segments `(server, share)` -> root `//server/share` (protected root floor; incomplete prefixes preserved safely without panic).
        - Verbatim drive (`\\?\C:\` / `//?/C:/` or bare `\\?\C:`): ASCII drive letter -> root `c:/` (protected root floor).
        - Regular UNC (`\\server\share` / `//server/share`): take 2 non-empty segments -> root `//server/share` (protected root floor; incomplete `//server` handled safely without panic).
        - Drive root (`C:\` / `C:/` or bare `C:`, strictly requiring `/`, `\`, or end-of-string after `:`, leaving drive-relative `C:foo` unrooted/non-panicking) -> root `c:/` (protected root floor).
        - Leading `/` or `\` -> root `/` (protected root floor).
      - Skip empty and `.` segments; pop previous normal segment on `..` without crossing any root floor (keep leading `..` only for relative paths).
      - Drop trailing `/` except bare `"/"` or `"c:/"`.
      - Apply `.to_lowercase()` (Unicode-aware for NTFS folder names).
  - `pub fn normalize_vst3_path(path: &Path) -> String`: calls `fs::canonicalize(path)` when the path exists on disk, then `normalize_vst3_path_lexical`; falls back to `normalize_vst3_path_lexical(path)` on error.
  - `pub fn normalize_disabled_vst3_paths<I, S>(paths: I) -> BTreeSet<String>`: applies `normalize_vst3_path_lexical` to each entry, dropping `""` (zero disk I/O, safe on startup).
- **Fast pre-scan discovery (no DLL / `moduleinfo.json` probing):**
  - `pub fn discover_vst3_bundles_in(roots: &[PathBuf]) -> Vec<DiscoveredVst3Bundle>`: calls `scanner::list_installed_vst3_in(roots)` and computes both `normalized_path` (`normalize_vst3_path`) and `lexical_path` (`normalize_vst3_path_lexical`) once on the discovery worker thread.
- **Pre-probe filtering:**
  - `pub struct FilteredVst3Paths { pub enabled: Vec<PathBuf>, pub disabled: Vec<PathBuf> }`.
  - `pub fn partition_enabled_vst3_paths(paths: &[PathBuf], disabled_paths: &BTreeSet<String>) -> FilteredVst3Paths`:
    - Fast-path 1: if `paths.is_empty()`, return empty `FilteredVst3Paths` with zero `fs::canonicalize` calls (avoids touching offline UNC entries in `disabled_paths`).
    - Fast-path 2: if `disabled_paths.is_empty()`, return all `paths` in `enabled` with zero `fs::canonicalize` calls.
    - Otherwise build a normalized lookup set from `disabled_paths` (skipping entries normalizing to `""`, inserting both lexical and—when existing on disk—canonicalized forms), then classify each candidate `p` as disabled if `normalize_vst3_path(p)` or `normalize_vst3_path_lexical(p)` is in the lookup set.

### 3.2 `crates/dawsu-application/src/preferences.rs` & `lib.rs`

- In `Preferences` (`crates/dawsu-application/src/lib.rs`):
  - Add:
    ```rust
    /// Normalized `.vst3` bundle paths skipped before probing during VST3 scans.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub disabled_vst3_paths: BTreeSet<String>,
    ```
  - Initialize to `BTreeSet::new()` in `Preferences::default()`.
- In `crates/dawsu-application/src/preferences.rs`:
  - Add `pub(super) fn normalize_disabled_vst3_paths(preferences: &mut Preferences)` delegating to `dawsu_audio_instruments::allowlist::normalize_disabled_vst3_paths` and invoke it in `Application::with_data_root` (zero disk I/O).
- Re-export `DiscoveredVst3Bundle`, `BlacklistEntry`, and `normalize_vst3_path_lexical` from `dawsu-application` (`lib.rs`) so `apps/native` never references `dawsu_audio_instruments`.

### 3.3 `crates/dawsu-application/src/vst3_allowlist.rs` (new, ~265 non-test LOC) & thin wiring

- **Consolidate VST3 scan & discovery orchestration in `vst3_allowlist.rs` (shrinking `vst3.rs`, `async_jobs.rs`, and `app_save_io.rs` below their baselines):**
  - Move `scan_dirs_with_blacklist` out of `vst3.rs:1155-1225` into `vst3_allowlist.rs` as `scan_dirs_with_filters(host_exe_result, dirs, blacklist, disabled_paths)`.
  - Move `spawn_vst3_scan`, `take_vst3_scan_result`, `poll_vst3_scan` out of `async_jobs.rs:144-183` into `vst3_allowlist.rs`.
  - Move `scan_vst3_plugins` and `retry_blocked_vst3_plugins` out of `app_save_io.rs:922-935` into `vst3_allowlist.rs`.
- **`Vst3ScanReport` & `scan_dirs_with_filters`:**
  - Add `#[serde(default)] pub disabled: Vec<PathBuf>` to `Vst3ScanReport` (`vst3.rs:76-83`). Document that `discovered_paths` contains *all* bundles found on disk (`enabled + disabled`), while `disabled` lists those skipped by `disabled_vst3_paths`. Update `Vst3ScanReport` literals in `vst3_allowlist.rs` (`poll_vst3_scan`) and `async_jobs.rs:1443`.
  - Inside `scan_dirs_with_filters`:
    1. `let discovered_paths = discover_vst3_paths_in(dirs);`
    2. `let FilteredVst3Paths { enabled, disabled } = partition_enabled_vst3_paths(&discovered_paths, disabled_paths);`
    3. If `enabled.is_empty()`, return `Ok((Vst3ScanReport { discovered_paths, plugins: Vec::new(), skipped: Vec::new(), blocked: Vec::new(), disabled, sidecar_available }, blacklist, false))` immediately—never resolving `host_exe_result`, never reading `moduleinfo.json`, never touching disabled bundles.
    4. Iterate *only* over `enabled` for `resolve_vst3_binary`, `blacklist.is_blocked`, `try_scan_moduleinfo`, and `scan_plugin(&host_exe, path)`.
- **`Vst3Manager` additions (`vst3.rs`, net LOC smaller than baseline):**
  - Store `last_scan_report: Option<Vst3ScanReport>` (updated in `apply_scan_result`) and expose `pub fn last_scan_report(&self) -> Option<&Vst3ScanReport>`.
  - Expose `pub fn blacklist_entries(&self) -> &[BlacklistEntry]`.
  - Add `scan_plugins_excluding`, `scan_in_dirs_excluding`, and `retry_blocked_plugins_excluding` taking `disabled_paths: &BTreeSet<String>` (clearing crash blacklist on retry while still respecting `disabled_paths`). Existing `scan_plugins`, `scan_in_dirs`, and `retry_blocked_plugins` delegate with `&BTreeSet::new()`.
- **`AsyncJobsState` (`async_jobs.rs`, net LOC smaller than baseline):**
  - Make `vst3_scan` and `vst3_scan_result` `pub(crate)`.
  - Add `pub(crate) vst3_discovery: crate::vst3_allowlist::Vst3DiscoverySlot` and `pub(crate) last_vst3_scan_error: Option<String>`.
  - Include `self.vst3_discovery.is_running()` in `AsyncJobsState::is_active()`.
  - In `poll_async_jobs()`:
    - On `vst3_scan` completion: clear `last_vst3_scan_error = None` on `Ok`, set `last_vst3_scan_error = Some(err.to_string())` on `Err` or worker disconnect.
    - Call `self.poll_vst3_bundle_discovery()`.
- **`Vst3DiscoverySlot` & `impl Application` (`vst3_allowlist.rs`):**
  - `Vst3DiscoverySlot` holds `rx: Option<mpsc::Receiver<(u64, Vec<DiscoveredVst3Bundle>)>>`, `generation: u64`, `bundles: Option<Vec<DiscoveredVst3Bundle>>`.
  - `poll_vst3_bundle_discovery()`: uses `try_take_channel` (always clearing `self.rx = None` on `Ok` and `Disconnected` so `is_running()` and `has_active_background_jobs()` return `false` immediately on settlement!). On `Ok((gen, list))` matching `generation`, stores `bundles = Some(list)` and bumps `view_revision`; on mismatched `gen`, discards stale list; on `Disconnected`, transitions to terminal `bundles = Some(Vec::new())` and bumps `view_revision` (preventing a 60 Hz respawn loop).
  - `invalidate_vst3_bundle_discovery(&mut self)`: wraps `generation += 1`, clears `rx = None` and `bundles = None`. Called from `set_drum_vst_search_dirs` (`app_drum_vst.rs:518-521`) and `scan_vst3_plugins` when `!extra_folders.is_empty()`.
  - `refresh_vst3_bundle_discovery(&mut self)`: if `self.async_jobs.vst3_discovery.is_running()`, returns immediately (preventing thread-spam); otherwise invalidates and spawns discovery.
  - `spawn_vst3_scan(&mut self, retry_blocked: bool)`: clears `last_vst3_scan_error = None`, clones `self.preferences.disabled_vst3_paths`, passes it to `scan_dirs_with_filters`.
  - `poll_vst3_scan(&mut self)`: fallback branch returns `self.vst3.last_scan_report().cloned()` if present, else cached-plugins report with `disabled: Vec::new()`.
  - `scan_vst3_plugins` & `retry_blocked_vst3_plugins`: delegate to `*_excluding(&self.preferences.disabled_vst3_paths)`, invalidate `vst3_discovery` if `!extra_folders.is_empty()`, update `last_vst3_scan_error` (`None` on `Ok`, `Some(err.clone())` on `Err`), and bump `view_revision`.
  - Read accessors: `is_vst3_bundle_discovery_running(&self) -> bool`, `discovered_vst3_bundles(&self) -> Option<&[DiscoveredVst3Bundle]>`, `is_vst3_scan_running(&self) -> bool`, `last_vst3_scan_report(&self) -> Option<&Vst3ScanReport>`, `last_vst3_scan_error(&self) -> Option<&str>`, `vst3_blacklist_entries(&self) -> &[BlacklistEntry]`, `disabled_vst3_paths(&self) -> &BTreeSet<String>`, `is_discovered_bundle_disabled(&self, bundle: &DiscoveredVst3Bundle) -> bool` (zero I/O), `is_vst3_bundle_disabled(&self, path: &Path) -> bool` (non-UI-loop).
  - Write mutators (all lexically normalize inputs, ignore `""`, deduplicate lexical aliases on canonical upgrade, and call `save_preferences()` only on change):
    - `set_vst3_bundles_disabled(&mut self, keys: &[(String, String)], disabled: bool)`: for each `(raw_norm, raw_lex)`, normalize lexically; on `disabled == true`, pick `primary` (`norm` if non-empty else `lex`), skip if empty, insert `primary`, and remove `lex` if `!lex.is_empty() && lex != primary`; on `disabled == false`, remove both `norm` and `lex` (when non-empty). One `save_preferences()` call if changed.
    - `set_vst3_bundle_disabled(&mut self, path: &Path, disabled: bool)`: computes `(normalize_vst3_path(path), normalize_vst3_path_lexical(path))` and delegates to `set_vst3_bundles_disabled`.
    - `set_vst3_normalized_path_disabled(&mut self, raw_path: &str, disabled: bool)`: lexically normalizes `raw_path`, delegates to `set_vst3_bundles_disabled` with `(norm, String::new())`.
    - `enable_all_vst3_bundles(&mut self)`: clears `preferences.disabled_vst3_paths`, saves if non-empty.
    - `disable_all_vst3_bundles(&mut self)`: collects `(normalized_path, lexical_path)` pairs from `discovered_vst3_bundles` and delegates to `set_vst3_bundles_disabled(..., true)`.

### 3.4 `apps/native/src/vst3_prefs.rs` (new, ~245 non-test LOC) & `apps/native/src/prefs.rs`

- Extract the VST3 section (`prefs.rs:846-905`) into `apps/native/src/vst3_prefs.rs`, shrinking `prefs.rs` by ~55 non-test LOC. Replace `Prefs.scanning` and `Prefs.scan` with `vst3: crate::vst3_prefs::Vst3PrefsState` (`filter: String` only).
- At the top of `vst3_prefs::section()`:
  - When `!app.is_vst3_scan_running()`, drain any settled one-shot result via `let _ = app.take_vst3_scan_result();` so a Preferences-initiated scan error never lingers in `vst3_scan_result` to surprise `drums.rs:321` later.
  - Auto-trigger `app.spawn_vst3_bundle_discovery()` once when `app.discovered_vst3_bundles().is_none() && !app.is_vst3_bundle_discovery_running()`.
- Apply UI mutations via deferred local action(s) after rendering immutable borrows from `app` (avoiding per-frame clones of the full bundle list).
- Layout inside `MIDI Input & VST3` tab:
  1. **Scan header & button:** `"VST3 plug-ins"` heading + `"Scan VST3 plug-ins"` / `"Scanning…"` button (disabled while `app.is_vst3_scan_running()`) + existing explanatory caption.
  2. **Scan summary & results:**
     - If `let Some(error) = app.last_vst3_scan_error()`, show `error` in `p.error`.
     - Else if `let Some(report) = app.last_vst3_scan_report()`:
       - `crate::prefs::scan_summary(plugins.len(), instruments, skipped)` verbatim.
       - If `!report.disabled.is_empty()`: `format!("{n} {} skipped (disabled below).", if n == 1 { "plug-in" } else { "plug-ins" })`.
       - If `!report.blocked.is_empty()`: existing blocked caption + `"Retry blocked plug-ins"` button (disabled while `scanning`).
     - **Failed / timed-out / blocked quick-Disable list:**
       - Source: if `last_vst3_scan_error().is_none()` and `let Some(report) = app.last_vst3_scan_report()`, combine `report.skipped` + `report.blocked`; otherwise use `app.vst3_blacklist_entries()`.
       - Rendered only when non-empty, with an explicit caption (`"Failed or blocked plug-ins:"` vs `"Previously blocked plug-ins:"`) inside a bounded `ScrollArea::vertical().id_salt("pref-vst3-failed").max_height(100.0).auto_shrink([false, true])`.
       - Wrap each row in `ui.push_id(("vst3-fail", idx, path), ...)`.
       - Fixed-slot **`Disable`** button (or muted `"Disabled"` label) *before* plugin name + truncated reason text.
       - Truncate `reason` via pure O(limit) helpers (`truncate_reason_line(reason, 120)` and `truncate_tooltip(reason, 400)` using `iter.by_ref().take(limit)` + `iter.next().is_some()`—never `.chars().count()` on the full 4 MiB string, never raw byte slicing).
       - Zero-I/O disabled check and click: match `normalize_vst3_path_lexical(path)` against `discovered_vst3_bundles` by `lexical_path` to reuse `(normalized_path, lexical_path)`, falling back to `lexical_path` if discovery hasn't returned yet.
     - **Scanned plug-ins list:** Shown when `last_vst3_scan_error().is_none()` and `report.plugins` is non-empty, in `ScrollArea::vertical().id_salt("pref-plugins").max_height(120.0).auto_shrink([false, true])`.
  3. **Bundle scan allowlist / disable checklist:**
     - Header row: `"Discovered .vst3 bundles"` + status text (`"Discovering…"` while `bundles.is_none()`, else `"{enabled} of {total} enabled"`) + **`Refresh list`** button (distinct from MIDI's `"Refresh"`, disabled while `discovering`, calling `app.refresh_vst3_bundle_discovery()`).
     - Controls row:
       - Search `TextEdit::singleline(&mut state.filter)` (`hint_text("Filter bundles…")`) + clear `"×"` button when non-empty.
       - Filter matches lowercased query against `bundle.label`, `bundle.normalized_path`, and `bundle.lexical_path` (all lowercased for cross-OS vendor/name matching).
       - When `state.filter.trim().is_empty()`: **`Enable all`** (enabled when `!discovering && (enabled_count < total || !app.disabled_vst3_paths().is_empty())`) and **`Disable all`** (enabled when `!discovering && enabled_count > 0`).
       - When `state.filter.trim()` is non-empty: **`Enable matching`** (enabled when `!discovering && matching_enabled < matching_total`) and **`Disable matching`** (enabled when `!discovering && matching_enabled > 0`), operating on matching `(normalized_path, lexical_path)` pairs via `set_vst3_bundles_disabled`.
     - Compact virtualized scrollable checklist (`ScrollArea::vertical().id_salt("pref-vst3-bundles").max_height(140.0).auto_shrink([false, true])`):
       - While `bundles.is_none()`: `"Discovering VST3 bundles…"`.
       - Else if `bundles.is_empty()`: `"No .vst3 bundles found in VST3 folders."`.
       - Else if `matching.is_empty()`: `"No bundles match filter."`.
       - Else `show_rows(ui, ui.spacing().interact_size.y, matching.len(), |ui, row_range| ...)`, wrapping each row in `ui.push_id((row_idx, &bundle.path), ...)`, rendering `ui.checkbox(&mut enabled, &bundle.label).on_hover_text(bundle.path.display().to_string())`, and recording any toggle for deferred `set_vst3_bundles_disabled`.
  4. **Drum map VST3 switch:** Moved cleanly from `prefs.rs:893-905`.

### 3.5 Exact files expected to touch or create

- **Create:**
  - `crates/dawsu-audio-instruments/src/allowlist.rs`
  - `crates/dawsu-application/src/vst3_allowlist.rs`
  - `apps/native/src/vst3_prefs.rs`
- **Edit:**
  - `crates/dawsu-audio-instruments/src/lib.rs` (export `allowlist`)
  - `crates/dawsu-application/src/lib.rs` (`mod vst3_allowlist;`, `disabled_vst3_paths` on `Preferences`, load normalization call, re-exports of `DiscoveredVst3Bundle`, `BlacklistEntry`, `normalize_vst3_path_lexical`)
  - `crates/dawsu-application/src/preferences.rs` (`normalize_disabled_vst3_paths` + round-trip tests)
  - `crates/dawsu-application/src/vst3.rs` (`disabled` field on `Vst3ScanReport`, `last_scan_report`, `blacklist_entries()`, `*_excluding` scan methods, remove moved `scan_dirs_with_blacklist`)
  - `crates/dawsu-application/src/async_jobs.rs` (make `vst3_scan`/`vst3_scan_result` `pub(crate)`, add `vst3_discovery` & `last_vst3_scan_error`, update `is_active()` & `poll_async_jobs()`, remove moved `spawn_vst3_scan`/`take_vst3_scan_result`/`poll_vst3_scan`, update `:1443`)
  - `crates/dawsu-application/src/app_save_io.rs` (remove moved `scan_vst3_plugins` & `retry_blocked_vst3_plugins`)
  - `crates/dawsu-application/src/app_drum_vst.rs` (call `self.invalidate_vst3_bundle_discovery()` in `set_drum_vst_search_dirs`)
  - `apps/native/src/main.rs` (`mod vst3_prefs;`)
  - `apps/native/src/prefs.rs` (replace `scanning`/`scan` with `vst3: vst3_prefs::Vst3PrefsState`, expose `pub(crate) fn caption`, delegate VST3 section to `vst3_prefs::section`)
  - `apps/native/src/smoke_tests.rs` (add `egui_kittest` test covering discovery, vendor filtering, toggles, bulk & matching enable/disable, scan, quick-Disable + follow-up re-scan, and reopen persistence)

## 4. Tasks

1. **Pre-scan discovery & path filter (`crates/dawsu-audio-instruments/src/allowlist.rs`, `lib.rs`):**
   - Implement `DiscoveredVst3Bundle`, `FilteredVst3Paths`, `normalize_vst3_str`, `normalize_vst3_path_lexical`, `normalize_vst3_path`, `normalize_disabled_vst3_paths`, `discover_vst3_bundles_in`, and `partition_enabled_vst3_paths`.
   - *Acceptance criterion:* Lists nested/flat `.vst3` bundles without probing binaries or `moduleinfo.json`; gates Windows prefixes/`\` strictly on `windows_rules == true` (collapsing `//Library/...` to `/Library/...` on Unix); handles verbatim drive & UNC, regular UNC, malformed/incomplete UNC, drive-relative `C:foo`, `.`/`..` clamping, Unicode casing, whitespace-only filtering, and `paths.is_empty()` / `disabled_paths.is_empty()` fast paths.
   - *Verify:* `cargo test -p dawsu-audio-instruments allowlist`.

2. **Preferences persistence (`crates/dawsu-application/src/lib.rs`, `preferences.rs`):**
   - Add `disabled_vst3_paths: BTreeSet<String>` with `#[serde(default, skip_serializing_if = "BTreeSet::is_empty")]`, normalize lexically on load in `Application::with_data_root`.
   - *Acceptance criterion:* Missing field deserializes empty (backward-compatible); unnormalized/duplicate stored paths normalize on load without disk I/O; `save_preferences()` persists via `dawsu_foundation::safe_write` and round-trips across `Application::with_data_root` restarts.
   - *Verify:* `cargo test -p dawsu-application preferences`.

3. **Thin `Application` wiring & pre-probe scan skip (`crates/dawsu-application/src/vst3_allowlist.rs`, `vst3.rs`, `async_jobs.rs`, `app_save_io.rs`, `app_drum_vst.rs`):**
   - Consolidate scan + discovery orchestration into `vst3_allowlist.rs` (shrinking `vst3.rs`, `async_jobs.rs`, and `app_save_io.rs`); filter disabled bundles before probing; retain `last_scan_report` and `last_vst3_scan_error` (both async and sync `Ok`/`Err`); clear `rx` on discovery settlement/disconnect; guard empty/alias keys in all mutators.
   - *Acceptance criterion:*
     - Disabled `.vst3` bundle with valid `moduleinfo.json` is NOT probed and appears in `report.disabled` (not `report.plugins`).
     - All-disabled scan (including bundle without `moduleinfo.json` and missing sidecar) returns `Ok(report)` with `report.disabled` populated and never spawns `dawsu-vst3-host`.
     - `retry_blocked_vst3_plugins` / `spawn_vst3_scan(true)` clears crash blacklist while still skipping user-disabled bundles; `scan_vst3_plugins(&extra_folders)` respects `disabled_vst3_paths`, invalidates discovery, and sets `last_vst3_scan_error` on `Err`.
     - Settled and disconnected discovery channels clear `rx` (`!is_vst3_bundle_discovery_running() && !has_active_background_jobs()`) and disconnected channels transition to terminal `Some(&[])`.
     - Empty/whitespace paths never insert `""`; lexical symlink alias upgrades to a single canonical entry on disable and clears completely on re-enable.
     - `dawsu-application --test architecture` passes with `vst3.rs`, `async_jobs.rs`, and `app_save_io.rs` below baseline.
   - *Verify:* `cargo test -p dawsu-application vst3_allowlist` and `cargo test -p dawsu-application --test architecture`.

4. **Native UI (`apps/native/src/vst3_prefs.rs`, `prefs.rs`, `main.rs`, `smoke_tests.rs`):**
   - Extract VST3 prefs UI to `vst3_prefs.rs`; drain settled `take_vst3_scan_result()` when idle; bound failed/blocked list in `ScrollArea(max_height(100.0))`; use `"Refresh list"` (disabled while discovering); implement O(limit) `truncate_reason_line` / `truncate_tooltip`; render empty states, header status, enabled guards on matching buttons, and virtualized checklist.
   - Unit tests in `vst3_prefs.rs`: `truncate_reason_line` / `truncate_tooltip` on 4 MiB single-line stderr, multi-line, whitespace-only, and multi-byte UTF-8; `Application::with_data_root` disk round-trip.
   - Headless `egui_kittest` test in `apps/native/src/smoke_tests.rs`: use cross-arch inner-binary helper; call `set_drum_vst_search_dirs(vec![scratch_vst_dir])` before `prefs.show_tab("midi")`; seed `VendorA/Alpha.vst3`, `VendorB/Beta.vst3`, and empty `Broken.vst3/`; verify off-thread discovery, checkbox toggle, vendor filter (`"vendora"`) + **Disable matching** / **Enable matching** + empty-match state, **Disable all** / **Enable all**, scan + quick-**Disable** on `Broken.vst3` + follow-up scan confirming `Broken.vst3` moves to `report.disabled`, drained `take_vst3_scan_result()`, and closing/reopening Preferences preserving scan results.
   - *Verify:* `cargo test -p dawsu-native`.

5. **Full verification gate, manual native check & PR:**
   - Run `node tools/verify-handoff.mjs --auto` (Clippy `-D warnings` + `cargo test --workspace --locked` + `cargo build -p dawsu-native --locked`).
   - Run the manual `dawsu-native` UI checklist on a copied map and record results + commit SHA in the PR.
   - Commit on `t3/vst3-scan-disable-allowlist`, push, open PR, and run mandatory independent `/ready-review` before merge.

## 5. Risks and mitigations

- **60 Hz UI stalls from filesystem calls (`fs::canonicalize` / `read_dir`) or 4 MiB stderr reasons:**
  - *Mitigation:* Directory walks and `fs::canonicalize` run only on worker threads; UI checks precomputed `(normalized_path, lexical_path)` in memory and truncates failure reasons in O(limit) without `.chars().count()`.
- **Scan completion race, cross-panel result stealing, orphaned `drums.rs` errors, and Preferences reopen wipe:**
  - *Mitigation:* Store `last_scan_report` on `Vst3Manager` and `last_vst3_scan_error` on `AsyncJobsState`; `Vst3PrefsState` keeps only `filter: String` and drains settled `take_vst3_scan_result()` while idle.
- **Permanent 60 Hz repaints or discovery respawn loop:**
  - *Mitigation:* `poll_vst3_bundle_discovery` uses `try_take_channel` (clearing `rx = None` on both `Ok` and `Disconnected`) and sets terminal `bundles = Some(Vec::new())` on disconnect; user retries via **Refresh list**.
- **Cross-platform path normalization & alias mismatches (Windows `\\?\`, UNC, 8.3 short names, symlinks, `..`, casing, Unix `//...`):**
  - *Mitigation:* Stack-based lexical normalizer gating Windows prefixes/`\` strictly on `windows_rules == true` + dual `(normalized_path, lexical_path)` tracking and alias deduplication in mutators.
- **LOC ratchet regressions on legacy files (`vst3.rs`, `async_jobs.rs`, `app_save_io.rs`, `prefs.rs`):**
  - *Mitigation:* Moving scan/discovery logic into `vst3_allowlist.rs` and VST3 prefs UI into `vst3_prefs.rs` shrinks all four legacy files below baseline (verified live by `architecture` tests).
- **Backward compatibility & rollback:** Both `Preferences::disabled_vst3_paths` and `Vst3ScanReport::disabled` use `#[serde(default)]`; reverting the PR leaves `preferences.json` forward-compatible.

## 6. Open assumptions & remaining risks

- **Manual `Browse…` load unaffected:** Disabling a bundle skips folder scans only; explicit `Browse…` picks in `DrumVstWindow` still load directly.
- **Manually edited external symlink or wrong-case macOS APFS path in `preferences.json`:** Scans canonicalize existing entries and still skip the bundle, while the zero-I/O UI checklist matches lexical/discovered keys until toggled—accepted narrow trade-off to keep startup and 60 Hz UI disk-free.
- **Offline Windows UNC paths in `disabled_vst3_paths` during non-empty scans:** `paths.is_empty()` skips canonicalization completely; non-empty background scans may still hit Win32 SMB timeout latency if an unreachable UNC path is manually stored in `disabled_vst3_paths` (acceptable narrow edge case, off UI thread).
- **`egui_kittest` interaction ergonomics:** Verify in Task 4 that the filter `TextEdit` and controls inside `prefs-body` (`<= 476 px`) remain cleanly queryable and clickable without clipping.
- **Non-UTF-8 Unix paths:** Serialized via `to_string_lossy()` matching existing `Preferences::recent` / `scanner.rs` conventions.
- **Already-cached `scanned_plugins()`:** Toggling checkboxes updates `disabled_vst3_paths` for the next scan without wiping already-cached `scanned_plugins()`, keeping accidental toggles instantly reversible without a rescan.
- **Sidecar execution in unit tests:** Pre-probe skipping is proved deterministically using a missing sidecar path (`Ok(report)` instead of `Err(SidecarNotBuilt)`); real `dawsu-vst3-host` probing of enabled non-`moduleinfo.json` bundles is covered by existing `scanner.rs` tests and the manual native checklist.
