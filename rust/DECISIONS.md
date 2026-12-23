# Decisions: dawsu! to a pure Rust app

> **Status:** Historical. The move finished in `v1.6.0-alpha.1`. For today's code see [docs/code-tour.md](../docs/code-tour.md).

Settled with Yoge on 2026-11-29 (popup rounds in the session that merged PR #170). Numbered in
order, never renumbered; a changed decision gets a new ADR that supersedes the old one.

## ADR-001: Rewrite the whole frontend in Rust
Status: accepted (2026-11-29)
Context: dawsu! is a Tauri app. The backend is Rust (13 crates, about 278 .rs files); the UI is
Svelte 5 with JavaScript (81 .svelte files about 18k lines, about 19k lines of .js) in a WebView.
`rust-anything analyze` marks the UI and `ui/src/lib` as "keep" (DOM code), so it can only port
logic, not screens.
Decision: every screen moves to Rust. No Svelte or JavaScript is left in the shipped app.
Consequences: the screens are written by hand in Rust; rust-anything ports only logic modules
and proves them with recorded cases (ADR-006).

## ADR-002: Native egui UI, no WebView
Status: accepted (2026-11-29)
Context: options were Leptos in Tauri's WebView, Dioxus, or a native toolkit (Slint or egui).
dawsu! is mostly custom-drawn: timeline, piano roll, meters, overview.
Decision: egui (eframe), with egui_dock for panels.
Consequences: no CSS; the look is rebuilt with egui's theming. Text layout, menus, file dialogs
(rfd stays) and window handling change. The timeline and roll are drawn with egui's painter.

## ADR-003: A parallel native app until it covers every feature
Status: accepted (2026-11-29)
Context: a native window cannot host Svelte parts, so the port cannot swap one screen at a time
inside the Tauri app.
Decision: a new binary, `apps/native` (dawsu-native), grows screen by screen beside the Tauri
app and uses the same Rust crates. The Tauri app keeps shipping until the native app covers every
feature; then Yoge decides the cutover.
Consequences: shared view logic that lives in `apps/tauri/src` today (scene snapshot, actions,
drum view, drum window) moves into a crate both apps use before the native screens that need it.

## ADR-004: Keep the VST3 sidecar host in C++
Status: accepted (2026-11-29)
Context: `native/vst3-host/host.cpp` (about 1,100 lines on Steinberg's VST3 SDK) runs Kontakt
and was proven live on 2026-11-29. rust-anything cannot port C++.
Decision: it stays C++; the native app talks to it as the Tauri app does.
Consequences: revisit after the cutover.

## ADR-005: Ported JavaScript is replaced
Status: accepted (2026-11-29)
Decision: rust-anything units use `--end-state replace`: the Rust replaces the JS, and the JS is
deleted at the cutover (the Tauri app keeps it until then, ADR-003).

## ADR-006: Proof is ported tests plus screenshots side by side
Status: accepted (2026-11-29)
Context: rust-anything's app recorder covers CLIs, HTTP servers and libraries, not a desktop UI.
Decision: each screen's UI tests (ui/tests, apps/tauri/tests) are ported to Rust with the same
assertions; logic modules go through rust-anything record, diff and gate; each ported screen gets
a side-by-side screenshot review against the Tauri one (same map, same state). Pixel identity is
not required (ADR-002 changes the look).

## ADR-007: Stop after each wave
Status: accepted (2026-11-29)
Decision: after each wave of MAP.md, stop and report to Yoge (units done, tests, screenshots,
what is left) and wait for the go-ahead.
