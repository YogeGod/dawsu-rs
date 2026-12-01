import assert from "node:assert/strict";
import { test } from "node:test";
import { render } from "svelte/server";
import { autoMatchDrumPreset, formatHostLatency, groupDrumInstruments } from "../src/lib/drumVst3.js";
import DrumInstrumentBar from "../src/parts/DrumInstrumentBar.svelte";

test("groupDrumInstruments keeps zero-plugin built-in kits alongside scanned VST3 plugins", () => {
  const grouped = groupDrumInstruments([
    { uid: "ggd1", name: "Kontakt 7 GGD", vendor: "NI", path: "C:/ggd.vst3", isInstrument: true },
  ]);
  assert.equal(grouped.builtin.length, 2);
  assert.equal(grouped.vst3.length, 1);
  assert.equal(autoMatchDrumPreset("Kontakt 7 GGD"), "GGD Matt Garstka");
  assert.equal(autoMatchDrumPreset("MT Power Drum Kit"), "General MIDI");
  assert.equal(formatHostLatency(512, 48000), "10.7 ms");
});

// The bar gets vst3_scan's report as it is: a Kontakt class that is an instrument shows, with the
// class id it loads by; an effect does not.
test("DrumInstrumentBar lists the instruments of a vst3_scan report", () => {
  const plugins = [
    { uid: "4E5453564B696B37", name: "Kontakt 7", vendor: "Native Instruments", path: "C:/VST3/Kontakt 7.vst3", is_instrument: true, is_effect: false },
    { uid: "FF01", name: "FabFilter Pro-Q 3", vendor: "FabFilter", path: "C:/VST3/Pro-Q 3.vst3", is_instrument: false, is_effect: true },
  ];
  const html = render(DrumInstrumentBar, { props: { open: true, plugins } }).body;
  assert.match(html, /Kontakt 7/);
  assert.doesNotMatch(html, /Pro-Q/);
  assert.equal(groupDrumInstruments(plugins).vst3[0].uid, "4E5453564B696B37");
});

test("DrumInstrumentBar renders built-in kits, scanned VST3 plugins, and fallback status", () => {
  const html = render(DrumInstrumentBar, {
    props: { open: true, sidecarAvailable: false, plugins: [] },
  }).body;
  assert.match(html, /dawsu! Stock Kit/);
  assert.match(html, /Custom Multi-Sampler/);
  assert.match(html, /Built-in mode/);
});

// Cubase-like: the toolbar's piano slot opens this list, with the instrument playing ticked; the
// plug-in's own window opens from the Edit instrument icon beside the slot, not from the list.
test("DrumInstrumentBar is the piano slot's list: instruments ticked, then the kit's actions", () => {
  const plugins = [{ uid: "K7", name: "Kontakt 7", vendor: "NI", path: "C:/VST3/Kontakt 7.vst3", is_instrument: true }];
  const loaded = render(DrumInstrumentBar, { props: { open: true, plugins, activeInstrumentId: "K7", onadvanced: () => {} } }).body;
  assert.match(loaded, /role="menu"/);
  assert.match(loaded, /aria-checked="true"[^>]*><span[^>]*>✓<\/span> <span[^>]*>Kontakt 7</);
  assert.match(loaded, /aria-checked="false"[^>]*><span[^>]*><\/span> <span[^>]*>dawsu! Stock Kit</);
  for (const action of ["Scan VST3", "Drum Map…", "VST3 Settings &amp; State…", "Bounce VST3 Kit…"]) assert.ok(loaded.includes(action), action);
  assert.doesNotMatch(loaded, /plug-in window/);
  assert.equal(render(DrumInstrumentBar, { props: { open: false, plugins } }).body.includes("role=\"menu\""), false);
});

// Regression: BUILTIN_DRUM_KITS entries carry `builtin: true` (no `kind`), so picking a built-in
// kit while a VST3 is loaded must recognize `choice.builtin` and toggle VST3 off.
test("DrumStudioHost recognizes choice.builtin to switch back to samples and updates sidecarAvailable on cache hit", async () => {
  const { readFileSync } = await import("node:fs");
  const host = readFileSync(new URL("../src/parts/DrumStudioHost.svelte", import.meta.url), "utf8");
  assert.match(host, /choice\.builtin/, "selectInstrument must check choice.builtin (BUILTIN_DRUM_KITS has no kind field)");
  const cacheBlock = host.slice(host.indexOf("if (!force)"), host.indexOf("scanning = true"));
  assert.match(cacheBlock, /sidecarAvailable\s*=/, "cached plugin lookup must also sync sidecarAvailable");
  const bar = readFileSync(new URL("../src/parts/DrumInstrumentBar.svelte", import.meta.url), "utf8");
  assert.match(bar, /key\s*!==\s*"scan".*onclose|onaction=\{key\s*=>\s*\{\s*if\s*\(key\s*!==\s*"scan"\)/, "Scan VST3 must keep the menu open so scanning status stays visible");
  const menu = readFileSync(new URL("../src/parts/InstrumentMenu.svelte", import.meta.url), "utf8");
  assert.match(menu, /style:bottom=/, "upward-opening InstrumentMenu must anchor via bottom so short lists do not float detached");
  const bounce = readFileSync(new URL("../src/parts/Vst3BounceModal.svelte", import.meta.url), "utf8");
  assert.match(bounce, /function close\(\)\s*\{\s*if \(busy\) oncancel\?\.\(\);\s*onclose\?\.\(\);\s*\}/, "Vst3BounceModal must cancel an active bounce in close()");
  assert.match(bounce, /Escape"\)\s*close\(\)/, "Escape must call close()");
  assert.match(bounce, /aria-label="Close" onclick=\{close\}/, "Close button must call close()");
  const lanes = readFileSync(new URL("../src/editor/lanes.js", import.meta.url), "utf8");
  assert.match(lanes, /live\?\.loaded\s*&&\s*live\.enabled\s*&&\s*!drumVst3\.enabled/, "Drum Map Setup must only report live VST3 playback when live.enabled is true");
});

test("DrumStudioHost auto-builds kit map after VST3 load and MapsetIntakeCard offers Drum VST3 kit starter", async () => {
  const { readFileSync } = await import("node:fs");
  const host = readFileSync(new URL("../src/parts/DrumStudioHost.svelte", import.meta.url), "utf8");
  assert.match(host, /kind:\s*"build_kit_map"/, "selectInstrument must auto-invoke build_kit_map after VST3 load");
  assert.match(host, /opts\?\.force\s*\?\s*true\s*:\s*!barOpen/, "openStudio must open idempotently when force is true");

  const barWithRebuild = render(DrumInstrumentBar, {
    props: { open: true, plugins: [], onrebuild: () => {} },
  }).body;
  assert.match(barWithRebuild, /Rebuild Kit Map from Instrument/);

  const intake = readFileSync(new URL("../src/parts/MapsetIntakeCard.svelte", import.meta.url), "utf8");
  assert.match(intake, /handleCreateHs\(selectedRefPath,\s*"vst3_kit"\)/);
  assert.match(intake, /Drum VST3 kit/);
});
