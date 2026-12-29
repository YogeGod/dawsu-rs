# dawsu! Timing

- This executable owns its eframe window and profile. Keep the editor out of startup and dependencies. Its only workspace dependency is dawsu-timing-session.
- UI coordinates use sound milliseconds. Read the cached beats, checks and waveform from the document. Delegate timing edits, undo, playback, drafts and output to the session. Use the session shift once when comparing the sheet with the imported map in the preview.
- Open file dialogs on a worker. Save As creates a new .osu beside the source. Never overwrite the original. Wait for writes on close and keep the window open on failure.
- Use Session::silent and synthetic inputs for headless tests. Set DAWSU_TIMING_SHOTS to a scratch directory and run the ignored render_timing_kittest test for 1280 × 720 and 1600 × 900 screenshots. Test device playback and native pickers separately on disposable files.
