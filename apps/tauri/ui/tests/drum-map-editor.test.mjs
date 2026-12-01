import assert from "node:assert/strict";
import { test } from "node:test";
import { render } from "svelte/server";
import { formatChokeGroup, formatMidiNoteLabel, groupDrumPresets } from "../src/lib/drumMapEditor.js";
import DrumMapEditorModal from "../src/parts/DrumMapEditorModal.svelte";

test("drumMapEditor formats MIDI notes, choke groups, and preset categories", () => {
  assert.equal(formatMidiNoteLabel(36), "C1 (36)");
  assert.equal(formatMidiNoteLabel(42), "F#1 (42)");
  assert.equal(formatMidiNoteLabel(null), "Unassigned");
  assert.equal(formatChokeGroup(1), "A");
  assert.equal(formatChokeGroup(null), "None");
  const grouped = groupDrumPresets([{ name: "Yoge Expanded Kit" }, { name: "GGD Matt Garstka" }]);
  assert.equal(grouped.free.length, 1);
  assert.equal(grouped.pro.length, 1);
});

test("DrumMapEditorModal renders Pad Test, MIDI Learn, and Choke Group selectors", () => {
  const html = render(DrumMapEditorModal, {
    props: {
      open: true,
      presets: [{ name: "Yoge Expanded Kit" }, { name: "GGD Matt Garstka" }],
      rows: [
        { id: "r1", name: "Closed Hat", midiNote: 42, chokeGroup: 1 },
        { id: "r2", name: "Open Hat", midiNote: 46, chokeGroup: 1 },
      ],
    },
  }).body;
  assert.match(html, /Closed Hat/);
  assert.match(html, /F#1 \(42\)/);
  assert.match(html, /▶ Test/);
  assert.match(html, /MIDI Learn/);
});

// The preset menu names the map the timeline uses, even one that is not a preset (the kit
// auto-detected from the mapset), instead of showing the first preset as if it were active.
test("DrumMapEditorModal shows the active drum map in its preset menu", () => {
  const html = render(DrumMapEditorModal, {
    props: { open: true, activePreset: "Auto-detected kit", presets: [{ name: "Full kit, all 12 samples" }], rows: [] },
  }).body;
  assert.match(html, /<option[^>]*selected[^>]*>Auto-detected kit<\/option>/);
  assert.match(html, /General MIDI/, "says what to do when Test plays nothing");
});

test("DrumMapEditorModal renders Rebuild from instrument enabled only when a Drum VST3 is loaded", () => {
  const withoutVst = render(DrumMapEditorModal, {
    props: { open: true, presets: [], rows: [], onrebuild: () => {}, canRebuild: false },
  }).body;
  assert.match(withoutVst, /Rebuild from instrument/);
  assert.match(withoutVst, /disabled[^>]*title="Load a Drum VST3 instrument first"/);

  const withVst = render(DrumMapEditorModal, {
    props: { open: true, presets: [], rows: [], onrebuild: () => {}, canRebuild: true },
  }).body;
  assert.match(withVst, /Rebuild from instrument/);
  assert.doesNotMatch(withVst, /disabled[^>]*title="Rebuild rows and MIDI notes from the loaded drum VST3"/);
});
