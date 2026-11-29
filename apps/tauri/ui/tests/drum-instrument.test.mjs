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
