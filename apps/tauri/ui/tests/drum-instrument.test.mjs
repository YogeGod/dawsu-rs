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

// Once a VST3 is loaded the bar offers its window, where a drum library's kit is chosen.
test("DrumInstrumentBar offers the loaded plug-in's window", () => {
  const plugins = [{ uid: "K7", name: "Kontakt 7", vendor: "NI", path: "C:/VST3/Kontakt 7.vst3", is_instrument: true }];
  const loaded = render(DrumInstrumentBar, { props: { open: true, plugins, activeInstrumentId: "K7", onopenwindow: () => {} } }).body;
  assert.match(loaded, /Show plug-in window/);
  const builtin = render(DrumInstrumentBar, { props: { open: true, plugins, activeInstrumentId: "builtin:stock", onopenwindow: () => {} } }).body;
  assert.doesNotMatch(builtin, /Show plug-in window/);
});
