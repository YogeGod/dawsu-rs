# dawsu-updater

GitHub Releases checks, checksum-verified downloads, and install-on-exit staging.

- Allowed production dependencies: `dawsu-foundation`, `serde`, `serde_json`, and stdlib.
- Keep checks and downloads synchronous inside this crate. Call them on workers from the UI.
- Keep curl HTTPS-only, with redirect, timeout, and response size limits. Stage downloads under the caller's app data and verify the checksum and portable ZIP layout before atomic publication.
- Canonicalize staged paths and recheck the checksum before launch. Strip Windows extended path prefixes before ShellExecuteW and the portable PowerShell helper.
- Keep tests offline. Keep the Inno Setup arguments aligned with `installer/dawsu.iss`.
- Module cap: 600 non-test LOC target, 800 hard cap per Rust file.
