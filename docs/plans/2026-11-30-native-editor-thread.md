# Plan: long jobs off the native app's UI thread

Status: draft, waiting for Yoge's approval. No code changes until it is approved.

## 1. Goal and non-goals

**Goal.** In `apps/native`, the jobs that take seconds stop freezing the window, and the bounce
renders can be cancelled, as in the Tauri app:

- render a VST3 kit preview, commit a kit bounce, render drums to WAVs;
- preview and commit a keysound bounce, Generate [Keysounds];
- load a VST3 plug-in: the drum instrument, a keysound track's instrument or SoundFont, a Mixer
  insert.

While one runs, the window keeps repainting and shows what runs, with **Cancel** for the renders.

**Non-goals.**

- A Tauri-style editor thread that owns the `Application` and answers messages. Every native
  window reads and edits the `Application` directly, through 71 `self.app` uses in `main.rs` and
  `&mut Application` parameters in every module. Turning all of that into messages is a rewrite
  of the UI layer, and the goal does not need it (see §3).
- Jobs that already run on their own threads: the VST3 scan (`spawn_vst3_scan`), drum detection,
  stem separation, the node graph run, export preview, and the Songs search.
- Showing the editor while a job runs. Tauri's UI keeps drawing its last view; native will show a
  busy screen (see §5).

## 2. Current state

- **The UI thread owns the app.** `apps/native/src/main.rs:56` builds `Native { app, … }` with
  `app: Application` owned by the egui app. `ui()` (`main.rs:190`) calls into it on the UI thread
  every frame.
- **`Application` is `Send`.** Checked 2026-11-30 with a throwaway test (`fn send<T: Send>()`;
  `send::<Application>()` compiled and passed, then was removed). The Tauri shell also runs it on
  a thread other than its UI (`apps/tauri/src/main.rs:377-378`, where `Application::for_desktop`
  is built inside `std::thread::spawn`).
- **The cancel token can be shared.** `BounceCancelToken` is an `Arc<AtomicBool>`
  (`crates/dawsu-application/src/bounce_plan.rs:23-40`) and a public field,
  `Application::bounce_cancel` (`crates/dawsu-application/src/lib.rs:645`). The renders reset it
  when they start and pass it to the host (`app_drum_vst.rs:482-483`, `:512-513`). Tauri cancels
  through a clone held outside its editor thread (`apps/tauri/src/main.rs:373-379`, and
  `drum_vst_action`'s `cancel_bounce` at `apps/tauri/src/commands/drum_and_graph.rs:190-192`).
- **The jobs that block the UI thread today:**
  - `bounce.rs:161`, `:173`: kit preview and commit.
  - `bounce.rs:276`: keysound preview and Generate.
  - `roll.rs:861`: Generate [Keysounds].
  - `drum_vst.rs:149`, `:160`: render WAVs, load.
  - `drums.rs:322`: the instrument slot's load.
  - `roll.rs:713`, `:721`: keysound `load_vst3`, `load_soundfont`.
  - `mixer.rs:464`: `mixer_fx_add_insert`.

  The bounce dialogs show "Rendering…" for one frame and then block (MAP.md W4-4).

## 3. Design

Share the app as `Arc<Mutex<Application>>`. A long job runs on a worker thread that holds the lock
for the whole job. While it runs, the UI does not touch the app: it draws a busy screen with the
job's name and, for renders, Cancel. Cancel sets the cancel token, a clone taken before the job
started.

```mermaid
flowchart LR
  UI["UI thread (egui frame)"] -- "try_lock() each frame" --> M[("Arc&lt;Mutex&lt;Application&gt;&gt;")]
  UI -- "jobs::spawn(name, cancel?, work)" --> S["Busy slot (Arc&lt;Mutex&lt;Option&lt;Busy&gt;&gt;&gt;)"]
  UI -- spawn --> W["Worker thread"]
  W -- "lock() for the whole job" --> M
  W -- "result over mpsc" --> P["Pending&lt;T&gt; in the window's state"]
  UI -- "Cancel: token.cancel()" --> T["BounceCancelToken clone"]
  W -. "checks" .-> T
  W -- "clears when done" --> S
```

**Why the busy slot is there.** It stops the job thread waiting forever:

- `jobs::spawn` sets the slot before it starts the thread.
- While the slot is set, the UI does not try the lock at all. It only draws the busy screen.
- This matters because `std::sync::Mutex` is not fair: a UI that called `try_lock` every frame
  could keep winning, and the job thread would never start.
- The worker clears the slot after it releases the lock, and sends its result.

**The pieces:**

1. **`jobs.rs` (new, about 80 lines):**
   - `spawn(app: &Arc<Mutex<Application>>, busy: &BusySlot, name, cancel: Option<BounceCancelToken>, work: impl FnOnce(&mut Application) -> T + Send + 'static) -> Pending<T>`.
   - `Pending<T>::poll() -> Option<T>`.
   - `busy_screen(ctx, &BusySlot)`: the job's name, a spinner and Cancel when there is a token.
   - A poisoned lock (the job panicked) becomes an error the window shows, not a crash:
     `into_inner()` on `PoisonError`, as Tauri's `guard` turns a fault into an error.
2. **`main.rs`:**
   - The field becomes `app: Arc<Mutex<Application>>`.
   - `ui()` starts with: if the busy slot is set, draw the busy screen and return. Otherwise
     `let shared = self.app.clone(); let Ok(mut guard) = shared.try_lock() else { busy screen; return };`
     and the body uses `app` (`&mut *guard`) in place of `self.app`. This is a mechanical rename;
     the other modules already take `&mut Application`.
   - The close guard: while a job runs, a close is cancelled and the busy screen says to wait or
     Cancel (Tauri answers "Wait for the current job to finish." at `apps/tauri/src/main.rs:667-668`).
3. **The listed jobs** move behind `jobs::spawn`. Each window keeps a `Pending<Result<…>>` and
   applies the answer when it arrives: the bounce dialogs' samples, Generate's status line,
   VST3 Settings' status, the roll's summary, the Mixer's snapshot. File pickers stay on the UI
   thread and run before the job starts.

## 4. Tasks

1. **`jobs.rs` with its tests.**
   - Done when:
     - a spawned job holds the lock, so `try_lock` fails while it runs;
     - its result comes back through `poll`;
     - the busy slot is set during the job and cleared after it;
     - a job that panics leaves an error, and the lock usable.
   - Verify: `cargo test -p dawsu-native jobs`.
2. **`main.rs` on the shared app, with the busy screen and the close guard.**
   - Done when everything behaves as before: the existing 48 tests pass and clippy is clean.
   - Verify:
     - `cargo test -q -p dawsu-native`;
     - `cargo clippy -p dawsu-native --all-targets -- -D warnings`;
     - a live smoke test on the scratch copy: open, Draw a hit, Ctrl+Z, Save to a backup copy,
       switch to Drums, Keysounds and the Mixer.
3. **The bounce jobs** (kit preview and commit, keysound preview, commit and Generate, Render
   drums to WAVs), with Cancel for the renders.
   - Done when:
     - during a kit preview with the VST3 host set, screenshots taken 1 s apart show the busy
       screen repainting (the spinner moves);
     - Cancel ends the render with the backend's cancelled error and nothing written;
     - the keysound bounce still writes `[Keysounds].osu` and its samples, as in the W4-4 check.
   - Verify:
     - live on the scratch copy, comparing the mapset folder listing before and after a
       cancelled render;
     - a unit test that a job built like the render, with a cancel token, sees `is_cancelled()`
       after the UI side calls `cancel()`.
4. **The VST3 and SoundFont loads** (drum instrument slot, VST3 Settings, keysound track, Mixer
   insert).
   - Done when loading Matt Garstka Signature Drums shows the busy screen instead of a frozen
     window, and the instrument ends loaded as before.
   - Verify: live with the VST3 host set; capture the window during the load.
5. **Docs.** MAP.md W4-4 and W3-1 drop "loads on the UI thread" and "no Cancel render" from their
   Left lists; HANDOFF.md names `jobs.rs`.
   - Verify: read the diff.

## 5. Risks and mitigations

- **The editor is hidden during a job.** A render or load shows only the busy screen, where Tauri
  keeps its last view frozen.
  - Mitigation: the busy screen names the job and offers Cancel. If Yoge wants the editor visible,
    a later step can draw a read-only last frame; that is not in this plan.
- **A job that never returns.** A plug-in that hangs inside the host leaves the busy screen up.
  - That is no worse than today's frozen window, and Cancel reaches renders. A hung load still has
    no way out; the VST3 host's own timeout, as the scan has, is the remedy, and it is out of scope.
- **A missed `self.app` in the rename.**
  - The compiler catches every use: the field's type changes, so nothing builds until all are
    moved.
- **Audio while the lock is held.** Playback runs on the audio backend's own thread, so it keeps
  playing. Space, transport keys and the playhead readout wait for the job, as Tauri's editor
  thread makes them wait.
- **A window that needs the app on the same frame as its job starts.**
  - `spawn` returns at once, and the window does not read the app again until its `Pending`
    answers. The next frame shows the busy screen, because the slot is set.
- **Rollback.** Each task is its own commit. Reverting task 3 or 4 puts that job back on the UI
  thread; reverting task 2 restores the owned `Application`.

## 6. Open assumptions

- Everything inside the listed `Application` calls is safe off the main thread.
  - No COM-on-STA calls are known on these paths: `open_external_url` needs STA, but it is not a
    job.
  - The VST3 editor window belongs to the host sidecar process, not to this thread. Opening a
    plug-in editor (`open_drum_vst_editor`) stays a UI-thread call, as today.
  - Not yet checked: whether the SoundFont loader or the audio-device side of `load_drum_vst`
    (which reads `live_sample_rate`) touches anything tied to the thread that created the
    `Application`. Task 4's live check is where this shows up.
- The jobs' running time is acceptable without progress numbers. The backend reports no
  per-sample progress for these renders, so the busy screen shows a spinner, not a percentage.
- `std::sync::Mutex` is enough; no new dependency.
