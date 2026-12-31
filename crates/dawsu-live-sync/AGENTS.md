# dawsu-live-sync

Layer 4 osu!stable Live Sync engine: built-in 120 Hz read-only `osu!stable` memory reader (`aob`, `stable_reader`), `tosu` loopback WebSocket fallback (`protocol`, `ws_client`, `source`), 2nd-order critically damped leader PLL & follower drift controller (`clock_lock`), 3-way hitsound diff-merge (`diff_merge`), and outbound `osu://edit/` URI & handler validation (`outbound`).

- Depend only on `dawsu-foundation`, `dawsu-osu-format`, `dawsu-hitsounding`, `serde`, `serde_json` (checked by `tests/crates/dawsu-live-sync/architecture.rs`). Never depend on `dawsu-audio`, `dawsu-application`, or UI crates; zero new external crates.
- Strictly Bancho-safe read-only FFI: `unsafe` is permitted ONLY inside `src/stable_reader.rs` (`#[cfg(windows)]`) for read-only Win32 `OpenProcess(PROCESS_VM_READ | PROCESS_QUERY_INFORMATION)` + `ReadProcessMemory` / `VirtualQueryEx` / toolhelp inspection with `// SAFETY:` comments and ABI size assertions. NEVER call `WriteProcessMemory`, inject DLLs, or open processes with write rights. Every other module remains zero `unsafe`.
- Loopback `127.0.0.1` only for `tosu` fallback. Reject `osu!lazer` cleanly; `osu!stable` editor only.
- Enforce canonical root containment under `Songs/` via `validate_songs_beatmap_path` and `dawsu_foundation::path::plain_os_path` (never hand-strip `\\?\`).
- Keep outbound URIs strictly formatted from clamped numeric timestamps (`0..=86_400_000 ms`) and numeric combo indices (`%20(1,2,3)`).
- Every production `.rs` file stays <=600 target / 800 hard non-test LOC.
