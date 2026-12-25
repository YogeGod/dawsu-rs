# Plan: Split `dawsu-application` God Objects & Clear Legacy Ratchets (Rev 2)

Finished. `Application` holds nine groups of state (`crates/dawsu-application/src/lib.rs`), the VST3 code is in `crates/dawsu-vst3`, and the big workflow test files are split into `crates/dawsu-application/src/tests/project_workflow/`. Current crate boundaries: the `AGENTS.md` of each crate. Left out of this plan: splitting `apps/native` into crates.

Older text: this file at commit edda3c21.
