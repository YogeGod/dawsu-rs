# dawsu-live-sync

Layer 4 osu!stable Live Sync engine: `tosu` loopback WebSocket protocol & RFC 6455 client (`protocol`, `ws_client`), 2nd-order critically damped leader PLL & follower drift controller (`clock_lock`), 3-way hitsound diff-merge (`diff_merge`), and outbound `osu://edit/` URI & handler validation (`outbound`).

- Depend only on `dawsu-foundation`, `dawsu-osu-format`, `dawsu-hitsounding`, `serde`, `serde_json` (checked by `tests/architecture.rs`). Never depend on `dawsu-audio`, `dawsu-application`, or UI crates; zero new external crates; zero `unsafe`.
- Loopback `127.0.0.1` only. Reject `osu!lazer` cleanly; `osu!stable` editor only.
- Enforce canonical root containment under `Songs/` via `validate_songs_beatmap_path` and `dawsu_foundation::path::plain_os_path` (never hand-strip `\\?\`).
- Keep outbound URIs strictly formatted from clamped numeric timestamps (`0..=86_400_000 ms`).
- Every production `.rs` file stays <=600 target / 800 hard non-test LOC.
