import assert from "node:assert/strict";
import { test } from "node:test";
import { render } from "svelte/server";
import { bridge } from "../src/lib/bridge.svelte.js";
import {
  PRACTICE_TRIED_KEY,
  SETUP_CHECKLIST_DISMISSED_KEY,
  SONGS_HIDE_OFFLINE_KEY,
  SONGS_FILTERS_KEY,
  DEFAULT_SONGS_FILTERS,
  GROUP_OPTIONS,
  SORT_OPTIONS,
  STARS_MAX,
  activeSongsFilters,
  cardDiffs,
  loadSongsFilters,
  normalizeSongsFilters,
  saveSongsFilters,
  setStarsBound,
  skippedKeywordsNote,
  songCardKey,
  songsFilterRequest,
  starsRangeLabel,
  starsText,
  intakeDifficulties,
  dismissSetupChecklist,
  isAudioOutputReady,
  isHitsoundVersion,
  isPracticeTried,
  isSetupChecklistDismissed,
  isSongsHideOffline,
  markPracticeTried,
  recentItems,
  recentMapName,
  recoveryState,
  setSongsHideOffline,
  setupChecklistState,
  songsCountLabel,
  songsSourceTooltip,
} from "../src/lib/startScreen.js";
import { sameUiView } from "../src/lib/view.js";
import { detectImageMime } from "../src/lib/mapsetBackground.js";
import StartScreen from "../src/parts/StartScreen.svelte";

const mapPath = "C:\\Songs\\1 yuikonnu - Chikyuu\\yuikonnu - Chikyuu Saigo no Kokuhaku wo (RealCuT) [Kokuhaku in 2019].osu";

test("startScreen helpers format recent map names and gate recovery offers", () => {
  assert.deepEqual(recentMapName(mapPath), ["yuikonnu - Chikyuu Saigo no Kokuhaku wo", "[Kokuhaku in 2019]"]);
  assert.deepEqual(recentMapName("C:/maps/recent.osu"), ["recent", ""]);
  assert.deepEqual(recentMapName("C:/maps/Some Pack.OSZ"), ["Some Pack", ""]);

  const items = recentItems({ recent: [mapPath, "C:/maps/recent.osu"] });
  assert.deepEqual(items, [
    { path: mapPath, name: "yuikonnu - Chikyuu Saigo no Kokuhaku wo", difficulty: "[Kokuhaku in 2019]" },
    { path: "C:/maps/recent.osu", name: "recent", difficulty: "" },
  ]);

  const enriched = recentItems({
    recent: [mapPath],
    recentMeta: [{ path: mapPath, background: "data:image/png;base64,AA==", isHs: true }],
  });
  assert.deepEqual(enriched, [
    {
      path: mapPath,
      name: "yuikonnu - Chikyuu Saigo no Kokuhaku wo",
      difficulty: "[Kokuhaku in 2019]",
      backgroundUrl: "data:image/png;base64,AA==",
      isHs: true,
    },
  ]);

  assert.equal(isHitsoundVersion("Hitsounds"), true);
  assert.equal(isHitsoundVersion("HS"), true);
  assert.equal(isHitsoundVersion("Normal HS"), true);
  assert.equal(isHitsoundVersion("Insane"), false);
  assert.equal(songsSourceTooltip("osu!.db"), "Indexed from osu! database");
  assert.equal(songsSourceTooltip("cache"), "Loaded from local Songs cache");
  assert.equal(songsSourceTooltip("folder-scan"), "Scanned from Songs folder");
  assert.equal(songsSourceTooltip("none"), "");

  const recovery = { error: "", offers: [{ id: "rec-1", mapset: "Song", difficulty: "Hard", created_ms: 1700000000000 }] };
  assert.equal(recoveryState({ hasDocument: true, recovery }, null).visible, false);
  assert.equal(recoveryState({ hasDocument: false, recovery }, { path: "a.osu" }).visible, false);
  const shown = recoveryState({ hasDocument: false, recovery }, null);
  assert.equal(shown.visible, true);
  assert.equal(shown.offers.length, 1);
  assert.equal(shown.offers[0].name, "Song [Hard]");
  assert.equal(recoveryState({ hasDocument: false, recovery: { error: "Unreadable", offers: [] } }, null).visible, true);
});

test("StartScreen renders actions, drop zone, resume, recent maps and recovery copies", () => {
  bridge.set({
    busy: false,
    hasDocument: true,
    showHome: true,
    recent: [mapPath, "C:/maps/recent.osu"],
    recovery: {
      error: "Check disk",
      offers: [{ id: "rec-1", mapset: "Mapset", difficulty: "Insane", created_ms: 1700000000000 }],
    },
  }, null);
  let html = render(StartScreen).body;
  for (const id of ["home-resume", "home-open", "home-create-hs", "home-open-osu", "home-import", "home-folders", "home-practice", "recovery", "recovery-entries", "home-recent", "recent"]) {
    assert.match(html, new RegExp('id="' + id + '"'), id);
  }
  assert.match(html, /Create Hitsound diff…/);
  assert.match(html, /Open from osu!/);
  assert.match(html, /class="home-drop"[^>]*>[\s\S]*?\.osu[\s\S]*?\.osz/);
  assert.doesNotMatch(html, /id="home-resume"[^>]*hidden/);
  assert.doesNotMatch(html, /id="home-recent"[^>]*hidden/);
  assert.match(html, /<strong>yuikonnu - Chikyuu Saigo no Kokuhaku wo<\/strong>\s*<span>\[Kokuhaku in 2019\]<\/span>/);
  assert.match(html, /id="recovery"[^>]*hidden/, "recovery stays hidden when hasDocument is true");

  bridge.set({
    busy: true,
    hasDocument: false,
    showHome: true,
    recent: [],
    recovery: {
      error: "Check disk",
      offers: [{ id: "rec-1", mapset: "Mapset", difficulty: "Insane", created_ms: 1700000000000 }],
    },
  }, null);
  html = render(StartScreen).body;
  assert.match(html, /id="home-resume"[^>]*hidden/);
  assert.match(html, /id="home-recent"[^>]*hidden/);
  assert.doesNotMatch(html, /id="recovery"[^>]*hidden/);
  assert.match(html, /Check disk/);
  assert.match(html, /aria-label="Restore Mapset \[Insane\]"[^>]*disabled/);
  assert.match(html, /id="home-open"[^>]*disabled/);
  assert.match(html, /id="home-import"[^>]*disabled/);
  assert.match(html, /id="home-folders"[^>]*disabled/);
  assert.match(html, /id="home-practice"[^>]*disabled/);
  assert.doesNotMatch(html, /\sstyle=/);
});

test("StartScreen shows Songs folder search when songsFolder is configured", () => {
  bridge.set({
    busy: false,
    hasDocument: false,
    showHome: true,
    recent: [],
    songsFolder: "",
  }, null);
  let html = render(StartScreen).body;
  assert.match(html, /id="home-songs"[^>]*hidden/);

  bridge.set({
    busy: false,
    hasDocument: false,
    showHome: true,
    recent: [],
    songsFolder: "C:\\osu!\\Songs",
  }, null);
  html = render(StartScreen).body;
  assert.doesNotMatch(html, /id="home-songs"[^>]*hidden/);
  assert.match(html, /id="home-songs-search"/);
  assert.match(html, /id="home-songs-refresh"/);
  assert.match(html, /id="home-songs-list"/);
  assert.doesNotMatch(html, /\sstyle=/);
});

test("Songs folder Hide offline maps toggle persists, labels the count and asks Rust to hide offline mapsets", async () => {
  const store = new Map();
  const storage = {
    getItem: key => store.get(key) ?? null,
    setItem: (key, value) => store.set(key, String(value)),
  };
  assert.equal(isSongsHideOffline(storage), false);
  setSongsHideOffline(storage, true);
  assert.equal(store.get(SONGS_HIDE_OFFLINE_KEY), "1");
  assert.equal(isSongsHideOffline(storage), true);
  setSongsHideOffline(storage, false);
  assert.equal(isSongsHideOffline(storage), false);
  assert.equal(isSongsHideOffline(null), false);

  assert.equal(songsCountLabel(5142, 312, false), `${(5142).toLocaleString()} mapsets`);
  assert.equal(songsCountLabel(5142, 312, true), `312 online of ${(5142).toLocaleString()} mapsets`);

  const previousStorage = globalThis.localStorage;
  globalThis.localStorage = storage;
  try {
    bridge.set({ busy: false, hasDocument: false, showHome: true, recent: [], songsFolder: "C:\\osu!\\Songs" }, null);
    const toggle = /<label class="home-songs-offline[^"]*"[^>]*>\s*<input id="home-songs-offline" type="checkbox"([^>]*?)\/?>\s*Hide offline maps\s*<\/label>/;
    let html = render(StartScreen).body;
    assert.match(html, toggle);
    assert.doesNotMatch(html.match(toggle)[1], /checked/);
    // The header keeps the toggle between the count and Refresh.
    assert.match(html, /id="home-songs-offline"[\s\S]*?id="home-songs-refresh"/);
    assert.match(html, /No mapsets found in Songs folder/);

    store.set(SONGS_HIDE_OFFLINE_KEY, "1");
    html = render(StartScreen).body;
    assert.match(html.match(toggle)[1], /checked/);
    assert.match(html, /No online mapsets found\. Turn off Hide offline maps to see every mapset\./);
  } finally {
    if (previousStorage === undefined) delete globalThis.localStorage;
    else globalThis.localStorage = previousStorage;
  }

  // Rust filters before its 50-result limit, so the search request carries the toggle,
  // and the debounced search effect reads it so flipping the toggle searches again.
  const { readFileSync } = await import("node:fs");
  const svelte = readFileSync(new URL("../src/parts/StartScreen.svelte", import.meta.url), "utf8");
  assert.match(svelte, /invoke\("songs_index_search", \{ query, refresh, onlineOnly, filters \}\)/);
  assert.match(svelte, /\$effect\(\(\) => \{\s*const folder = songsFolder;\s*const query = songsQuery;\s*const onlineOnly = songsHideOffline;\s*const filters = songsFilterRequest\(songsFilters, songsWantedGroup\);/);
  // The open group a result reports must not feed the search effect, or each grouped search runs twice.
  assert.match(svelte, /songsOpenGroup = res\?\.openGroup \?\? "";/);
  assert.match(svelte, /onclick=\{\(\) => \{ songsWantedGroup = group\.title; \}\}/);
  // "Clear filters" also leaves the My maps group, which the empty message names as a filter.
  assert.match(svelte, /group: songsFilters\.group === "myMaps" \? "none" : songsFilters\.group/);
  assert.match(svelte, /runSongsSearch\(query, false, onlineOnly, filters\)/);
});

test("Songs folder grid uses max-content rows and never collapses 50+ cards inside max-height", async () => {
  const { readFileSync } = await import("node:fs");
  const svelte = readFileSync(new URL("../src/parts/StartScreen.svelte", import.meta.url), "utf8");
  const intake = readFileSync(new URL("../src/parts/MapsetIntakeCard.svelte", import.meta.url), "utf8");
  assert.match(svelte, /:global\(#home\)\s*\.home-panel\.has-right-intake\s*\{[^}]*justify-items:\s*stretch;/);
  assert.match(svelte, /\.home-right-intake\s*\{[^}]*width:\s*100%;[^}]*min-width:\s*0;/);
  assert.match(svelte, /\.home-songs\s*\{[^}]*display:\s*flex;\s*flex-direction:\s*column;/);
  assert.match(svelte, /\.home-songs-list\s*\{[^}]*grid-auto-rows:\s*max-content;[^}]*align-content:\s*start;/);
  assert.doesNotMatch(svelte, /\.home-song-set\s*\{[^}]*overflow:\s*hidden/);
  assert.match(svelte, /\.home-panel\.has-right-intake\s*\.home-main\s*\.home-actions/);
  assert.match(svelte, /\.home-panel\.has-right-intake\s*\.home-setup-list/);
  assert.match(svelte, /home-song-backdrop/);
  assert.match(svelte, /home-song-bg/);
  assert.match(intake, /\.intake-path\s*\{[^}]*white-space:\s*normal;/);
});

test("detectImageMime recognizes PNG, JPEG, WebP, GIF, and BMP magic headers", () => {
  assert.equal(detectImageMime(new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])), "image/png");
  assert.equal(detectImageMime(new Uint8Array([0xff, 0xd8, 0xff, 0xe0])), "image/jpeg");
  assert.equal(detectImageMime(new Uint8Array([0x52, 0x49, 0x46, 0x46, 0, 0, 0, 0, 0x57, 0x45, 0x42, 0x50])), "image/webp");
  assert.equal(detectImageMime(new Uint8Array([0x47, 0x49, 0x46, 0x38, 0x39, 0x61])), "image/gif");
  assert.equal(detectImageMime(new Uint8Array([0x42, 0x4d, 0, 0])), "image/bmp");
  assert.equal(detectImageMime(new Uint8Array([1, 2, 3, 4])), "");
  assert.equal(detectImageMime(new Uint8Array([])), "");
});

test("setupChecklistState tracks 4-step live progress, practice completion, audio check, and dismissal", () => {
  const store = new Map();
  const storage = {
    getItem: key => store.get(key) ?? null,
    setItem: (key, value) => store.set(key, String(value)),
  };

  assert.equal(isSetupChecklistDismissed(storage), false);
  assert.equal(isPracticeTried(storage), false);
  assert.equal(isAudioOutputReady(""), false);
  assert.equal(isAudioOutputReady("Audio unavailable"), false);
  assert.equal(isAudioOutputReady("AUDIO UNAVAILABLE"), false);
  assert.equal(isAudioOutputReady("Speakers (Realtek)"), true);

  const empty = setupChecklistState(
    { outputDevice: "Audio unavailable", songsFolder: "", keyPreset: null, firstLaunch: true, recent: [] },
    false
  );
  assert.equal(empty.visible, true);
  assert.equal(empty.allDone, false);
  assert.equal(empty.completedCount, 0);
  assert.equal(empty.totalCount, 4);
  assert.deepEqual(empty.steps.map(s => [s.id, s.done, s.stateLabel, s.action]), [
    ["audio", false, "Set output", "audio"],
    ["songs-folder", false, "Choose", "folders"],
    ["shortcut-style", false, "Choose", "shortcuts"],
    ["first-map", false, "Try practice", "tryPractice"],
  ]);

  const partial = setupChecklistState(
    { outputDevice: "Speakers (Realtek)", songsFolder: "C:\\osu!\\Songs", keyPreset: "DAW", firstLaunch: false, recent: [] },
    false
  );
  assert.equal(partial.visible, true);
  assert.equal(partial.completedCount, 3);
  assert.deepEqual(partial.steps.map(s => [s.id, s.done, s.stateLabel]), [
    ["audio", true, "Ready"],
    ["songs-folder", true, "Set"],
    ["shortcut-style", true, "DAW"],
    ["first-map", false, "Try practice"],
  ]);

  markPracticeTried(storage);
  assert.equal(store.get(PRACTICE_TRIED_KEY), "1");
  assert.equal(isPracticeTried(storage), true);
  const completedByPractice = setupChecklistState(
    { outputDevice: "Speakers (Realtek)", songsFolder: "C:\\osu!\\Songs", keyPreset: "osu!", firstLaunch: false, recent: [] },
    false,
    { practiceTried: isPracticeTried(storage) }
  );
  assert.equal(completedByPractice.allDone, true);
  assert.equal(completedByPractice.visible, false);

  const complete = setupChecklistState(
    { outputDevice: "Speakers (Realtek)", songsFolder: "C:\\osu!\\Songs", keyPreset: "osu!", firstLaunch: false, recent: [mapPath] },
    false
  );
  assert.equal(complete.allDone, true);
  assert.equal(complete.visible, false);

  dismissSetupChecklist(storage);
  assert.equal(store.get(SETUP_CHECKLIST_DISMISSED_KEY), "1");
  assert.equal(isSetupChecklistDismissed(storage), true);
  assert.equal(setupChecklistState({ outputDevice: "", songsFolder: "", keyPreset: null, recent: [] }, true).visible, false);
});

test("sameUiView detects keyPreset, firstLaunch, and isPracticeMapset transitions", () => {
  const base = { busy: false, songsFolder: "", hitsoundLibrary: "", outputDevice: "", keyPreset: "", firstLaunch: true, isPracticeMapset: false, recent: [], warnings: [], outputProblems: [] };
  assert.equal(sameUiView(base, { ...base }), true);
  assert.equal(sameUiView(base, { ...base, keyPreset: "DAW" }), false);
  assert.equal(sameUiView(base, { ...base, firstLaunch: false }), false);
  assert.equal(sameUiView(base, { ...base, isPracticeMapset: true }), false);
});

test("StartScreen renders compact Ready checklist when incomplete and hides when dismissed or complete", () => {
  const previousStorage = globalThis.localStorage;
  const store = new Map();
  globalThis.localStorage = {
    getItem: key => store.get(key) ?? null,
    setItem: (key, value) => store.set(key, String(value)),
  };

  try {
    // Incomplete: visible with compact 4-pill Ready strip and disables first-map once done.
    bridge.set({
      busy: false,
      hasDocument: false,
      showHome: true,
      outputDevice: "Speakers (Realtek)",
      songsFolder: "C:\\osu!\\Songs",
      keyPreset: null,
      firstLaunch: true,
      recent: [],
    }, null);
    let html = render(StartScreen).body;
    assert.match(html, /id="home-setup"/);
    assert.doesNotMatch(html, /id="home-setup"[^>]*hidden/);
    assert.match(html, /Ready/);
    assert.match(html, /2 of 4 ready/);
    assert.match(html, /data-step="audio"[^>]*>[\s\S]*?Ready/);
    assert.match(html, /data-step="songs-folder"[^>]*>[\s\S]*?Set/);
    assert.match(html, /data-step="shortcut-style"[^>]*>[\s\S]*?Choose/);
    assert.match(html, /data-step="first-map"[^>]*>[\s\S]*?Try practice/);
    assert.match(html, /id="home-setup-dismiss"/);
    assert.doesNotMatch(html, /\sstyle=/);

    // Practice tried via localStorage flips first-map to done + disabled when checklist stays open.
    store.set(PRACTICE_TRIED_KEY, "1");
    html = render(StartScreen).body;
    assert.match(html, /3 of 4 ready/);
    assert.match(html, /data-step="first-map"[^>]*disabled/);

    // All 4 complete: automatically hidden.
    bridge.set({
      busy: false,
      hasDocument: false,
      showHome: true,
      outputDevice: "Speakers (Realtek)",
      songsFolder: "C:\\osu!\\Songs",
      keyPreset: "DAW",
      firstLaunch: false,
      recent: [],
    }, null);
    html = render(StartScreen).body;
    assert.match(html, /id="home-setup"[^>]*hidden/);

    // Dismissed in localStorage: stays hidden even when incomplete.
    store.clear();
    store.set(SETUP_CHECKLIST_DISMISSED_KEY, "1");
    bridge.set({
      busy: false,
      hasDocument: false,
      showHome: true,
      outputDevice: "Audio unavailable",
      songsFolder: "",
      keyPreset: null,
      firstLaunch: true,
      recent: [],
    }, null);
    html = render(StartScreen).body;
    assert.match(html, /id="home-setup"[^>]*hidden/);
  } finally {
    if (previousStorage === undefined) delete globalThis.localStorage;
    else globalThis.localStorage = previousStorage;
  }
});

test("StartScreen recovery cards group Restore and Discard for each copy", () => {
  bridge.set({
    busy: false,
    hasDocument: false,
    showHome: true,
    recent: [],
    recovery: {
      error: "",
      offers: [
        { id: "rec-1", mapset: "Mapset", difficulty: "Insane", created_ms: 1700000000000 },
        { id: "rec-2", mapset: "Other", difficulty: "Hard", created_ms: 1700000001000 },
      ],
    },
  }, null);
  const html = render(StartScreen).body;
  const entries = [...html.matchAll(/<div class="recovery-entry">([\s\S]*?)<\/div><\/div>/g)].map(match => match[1]);
  assert.equal(entries.length, 2);
  assert.match(entries[0], /aria-label="Restore Mapset \[Insane\]"/);
  assert.match(entries[0], /aria-label="Discard Mapset \[Insane\]"/);
  assert.match(entries[1], /aria-label="Discard Other \[Hard\]"/);
  assert.match(entries[0], /title="Moves this copy to the recovery archive folder"[^>]*>Discard</);
  assert.doesNotMatch(html, /\sstyle=/);
});

test("sameUiView detects an autosave interval change and treats a missing one as 30 s", () => {
  const base = { busy: false, songsFolder: "", hitsoundLibrary: "", outputDevice: "", recent: [], warnings: [], outputProblems: [] };
  assert.equal(sameUiView({ ...base, autosaveIntervalSecs: 30 }, base), true);
  assert.equal(sameUiView({ ...base, autosaveIntervalSecs: 30 }, { ...base, autosaveIntervalSecs: 15 }), false);
  assert.equal(sameUiView({ ...base, autosaveIntervalSecs: 0 }, base), false);
});

test("a Songs card's difficulty chip wraps a long name instead of cutting off what tells two copies apart", async () => {
  // "... (copy)" and "... (copy) (1)" both showed as "Echoes Through Eternal Time (co...".
  const { readFileSync } = await import("node:fs");
  const css = readFileSync(new URL("../src/parts/StartScreen.svelte", import.meta.url), "utf8").split("<style>")[1];
  const rule = css.match(/\.home-song-diff > span:first-child\s*\{([^}]*)\}/)?.[1] ?? "";
  assert.doesNotMatch(rule, /nowrap|ellipsis/);
  assert.match(rule, /overflow-wrap:\s*anywhere;/);
  assert.match(rule, /white-space:\s*normal;/, "the chip is a <button>: it inherits white-space:nowrap");
});

test("a Songs card's mapset title and mapper wrap instead of cutting off the song name", async () => {
  // "Arch Echo - SUPER SUDDEN DEATH (Yoge God) (26)" showed as "Arch Echo - SUPER SUDDEN D...".
  const { readFileSync } = await import("node:fs");
  const css = readFileSync(new URL("../src/parts/StartScreen.svelte", import.meta.url), "utf8").split("<style>")[1];
  for (const selector of [".home-song-meta strong", ".home-song-creator"]) {
    const rule = css.match(new RegExp(selector.replace(/[.]/g, "\\.") + String.raw`\s*\{([^}]*)\}`))?.[1] ?? "";
    assert.ok(rule, `${selector} rule found`);
    assert.doesNotMatch(rule, /nowrap|ellipsis/, selector);
    assert.match(rule, /overflow-wrap:\s*anywhere;/, selector);
    // Both sit in a <button>, which inherits white-space:nowrap from legacy-chrome.css.
    assert.match(rule, /white-space:\s*normal;/, selector);
  }
});

test("a Recent map's mapset name and difficulty wrap instead of cutting off", async () => {
  // "Camellia - crystallized" showed as "Camellia - crystal..." in the Recent list.
  const { readFileSync } = await import("node:fs");
  const css = readFileSync(new URL("../src/parts/StartScreen.svelte", import.meta.url), "utf8").split("<style>")[1];
  for (const selector of ["strong", "span"]) {
    const rule = css.match(new RegExp(String.raw`:global\(#home \.home-recent-row \.home-recent-map > ${selector}\)\s*\{([^}]*)\}`))?.[1] ?? "";
    assert.ok(rule, `${selector} rule found`);
    // legacy-chrome.css gives the name nowrap + ellipsis; this rule must win with wrapping.
    assert.match(rule, /white-space:\s*normal;/, selector);
    assert.match(rule, /overflow-wrap:\s*anywhere;/, selector);
    assert.match(rule, /min-width:\s*0;/, selector);
  }
});

test("a mapset's difficulty names wrap in the open-mapset card instead of cutting off", async () => {
  // A pack's "(TECH) Reluctantly Accepting Temporary Overexhaustion ..." showed cut off.
  const { readFileSync } = await import("node:fs");
  const css = readFileSync(new URL("../src/parts/MapsetIntakeCard.svelte", import.meta.url), "utf8").split("<style>")[1];
  const rule = css.match(/\.intake-diff-name\s*\{([^}]*)\}/)?.[1] ?? "";
  assert.doesNotMatch(rule, /nowrap|ellipsis/);
  assert.match(rule, /overflow-wrap:\s*anywhere;/);
  assert.match(rule, /white-space:\s*normal;/, "the name sits in a <button>: it inherits white-space:nowrap");
});

test("a Songs card shows at most 6 difficulty chips and a '+N more' chip, not a wall of every diff", async () => {
  // A scratch mapset with ~50 copies of one diff filled a card with chips ("300%", "300%!", "(copy)", ...).
  const diffs = Array.from({ length: 50 }, (_, i) => ({ version: `D${i}`, path: `x/${i}.osu`, mode: 0 }));
  const capped = cardDiffs(diffs);
  assert.deepEqual(capped.shown.map(d => d.version), ["D0", "D1", "D2", "D3", "D4", "D5"]);
  assert.equal(capped.hidden, 44);
  assert.deepEqual(cardDiffs(diffs.slice(0, 6)), { shown: diffs.slice(0, 6), hidden: 0 });
  assert.deepEqual(cardDiffs(undefined), { shown: [], hidden: 0 });
  const { readFileSync } = await import("node:fs");
  const part = readFileSync(new URL("../src/parts/StartScreen.svelte", import.meta.url), "utf8");
  assert.match(part, /\{#each cardDiffs\(set\.diffs\)\.shown as diff \(diff\.path\)\}/);
  assert.match(part, /\+\{cardDiffs\(set\.diffs\)\.hidden\} more/);
});

test("Songs filters: lazer's Sort/Group menus minus what osu!stable cannot back, saved choices checked on load", () => {
  assert.deepEqual(SORT_OPTIONS.map(o => o.label), [
    "Artist", "Mapper", "BPM", "Date added", "Difficulty", "Last played", "Length", "Source", "Title",
  ]);
  const groups = GROUP_OPTIONS.map(o => o.label);
  assert.equal(groups[0], "No groups");
  for (const missing of ["Date ranked", "Date submitted", "Favourites"]) assert.ok(!groups.includes(missing), missing);
  for (const kept of ["Collections", "My maps", "Rank achieved", "Ranked status"]) assert.ok(groups.includes(kept), kept);

  const store = new Map();
  const storage = { getItem: k => store.get(k) ?? null, setItem: (k, v) => store.set(k, String(v)) };
  assert.deepEqual(loadSongsFilters(storage), DEFAULT_SONGS_FILTERS);
  saveSongsFilters(storage, { ...DEFAULT_SONGS_FILTERS, sort: "bpm", group: "collections", mode: "1", converts: false, collection: "good", starsMin: 3.25 });
  assert.deepEqual(loadSongsFilters(storage), { ...DEFAULT_SONGS_FILTERS, sort: "bpm", group: "collections", mode: "1", converts: false, collection: "good", starsMin: 3.3 });
  // Broken or unknown saved values fall back instead of leaving an empty list.
  store.set(SONGS_FILTERS_KEY, "{not json");
  assert.deepEqual(loadSongsFilters(storage), DEFAULT_SONGS_FILTERS);
  store.set(SONGS_FILTERS_KEY, JSON.stringify({ sort: "dateRanked", group: "favourites", mode: 7, starsMin: 9, starsMax: 2 }));
  assert.deepEqual(loadSongsFilters(storage), DEFAULT_SONGS_FILTERS);
  assert.deepEqual(normalizeSongsFilters(null), DEFAULT_SONGS_FILTERS);
  assert.deepEqual(loadSongsFilters({ getItem() { throw new Error("denied"); } }), DEFAULT_SONGS_FILTERS);
});

test("Songs filters: the request leaves a slider at its end unbounded and only sends an open group while grouping", () => {
  assert.deepEqual(songsFilterRequest(DEFAULT_SONGS_FILTERS, "A"), {
    sort: "artist", group: "none", openGroup: null, mode: null, converts: true, collection: null, starsMin: null, starsMax: null,
  });
  const f = { ...DEFAULT_SONGS_FILTERS, group: "artist", mode: "3", collection: "tech", starsMin: 2.5, starsMax: 6 };
  assert.deepEqual(songsFilterRequest(f, "C"), {
    sort: "artist", group: "artist", openGroup: "C", mode: 3, converts: true, collection: "tech", starsMin: 2.5, starsMax: 6,
  });
  // The handles keep 0.1 apart, as in osu!lazer.
  assert.equal(setStarsBound({ ...DEFAULT_SONGS_FILTERS, starsMax: 4 }, "min", 7).starsMin, 3.9);
  assert.equal(setStarsBound({ ...DEFAULT_SONGS_FILTERS, starsMin: 5 }, "max", 1).starsMax, 5.1);
  // A 0.1 gap survives the request and the save (5.1 - 5 is a hair under 0.1 in floating point).
  for (const [starsMin, starsMax] of [[5, 5.1], [4.5, 4.6], [3, 3.1], [9.9, 10]]) {
    const req = songsFilterRequest({ ...DEFAULT_SONGS_FILTERS, starsMin, starsMax });
    assert.deepEqual([req.starsMin, req.starsMax], [starsMin, starsMax]);
  }
  assert.equal(songsFilterRequest({ ...DEFAULT_SONGS_FILTERS, starsMin: 10, starsMax: STARS_MAX }).starsMin, 10);
  assert.deepEqual(normalizeSongsFilters({ starsMin: 5, starsMax: 5 }), DEFAULT_SONGS_FILTERS);
  assert.equal(starsRangeLabel(DEFAULT_SONGS_FILTERS), "0.0 to no limit");
  assert.equal(starsRangeLabel({ starsMin: 2, starsMax: 6.5 }), "2.0 to 6.5");
  assert.equal(STARS_MAX, 10.1);
  assert.deepEqual(activeSongsFilters(DEFAULT_SONGS_FILTERS), []);
  assert.deepEqual(activeSongsFilters({ ...DEFAULT_SONGS_FILTERS, mode: "1", starsMin: 4, collection: "tech" }),
    ["osu!taiko", "stars 4.0 to no limit", 'collection "tech"']);
  assert.equal(skippedKeywordsNote([]), "");
  assert.equal(skippedKeywordsNote(["ranked", "divisor"]), "Skipped ranked=, divisor=: osu!stable does not store ranked dates or the beat divisor.");
  // Floored like osu!lazer, so the chip agrees with `stars=5.25` (which floors too).
  assert.equal(starsText(5.256), "5.25★");
  assert.equal(starsText(6.999), "6.99★");
  assert.equal(starsText(5.29), "5.29★");
  assert.equal(starsText(0), "");
});

test("a Songs card shows only the difficulties that pass the filters, keyed per card", () => {
  const set = {
    folder: "1 A - T",
    diffs: [
      { version: "Expert", path: "x/e.osu", matched: true },
      { version: "Easy", path: "x/a.osu", matched: false },
    ],
  };
  assert.deepEqual(cardDiffs(set.diffs).shown.map(d => d.version), ["Expert"]);
  assert.equal(songCardKey(set), "1 A - T|x/e.osu");
  // An older backend sends no `matched`: every difficulty shows.
  assert.equal(cardDiffs([{ version: "Old", path: "o.osu" }]).shown.length, 1);
});

test("StartScreen renders the labelled Songs filter row and a Clear filters way out of an empty list", async () => {
  const store = new Map();
  const previousStorage = globalThis.localStorage;
  globalThis.localStorage = { getItem: k => store.get(k) ?? null, setItem: (k, v) => store.set(k, String(v)) };
  try {
    bridge.set({ busy: false, hasDocument: false, showHome: true, recent: [], songsFolder: "C:\\osu!\\Songs" }, null);
    let html = render(StartScreen).body;
    for (const id of ["home-songs-mode", "home-songs-converts", "home-songs-stars-min", "home-songs-stars-max", "home-songs-sort", "home-songs-group", "home-songs-collection"]) {
      assert.match(html, new RegExp(`id="${id}"`), id);
    }
    for (const label of ["Mode", "Show converted maps", "Stars", "Sort by", "Group by", "Collection"]) {
      assert.match(html, new RegExp(`>\\s*${label}\\b`), label);
    }
    assert.match(html, /id="home-songs-converts"[^>]*disabled/, "converts waits for a mode");
    assert.match(html, /title="Pick a mode first"/);
    assert.match(html, /0\.0 to no limit/);
    assert.match(html, /All mapsets/);
    assert.doesNotMatch(html, /id="home-songs-clear"/);

    store.set(SONGS_FILTERS_KEY, JSON.stringify({ mode: "1", starsMin: 4 }));
    html = render(StartScreen).body;
    assert.match(html, /No mapsets match these filters: osu!taiko, stars 4\.0 to no limit\./);
    assert.match(html, /id="home-songs-clear"[^>]*>Clear filters</);
    assert.doesNotMatch(html, /id="home-songs-converts"[^>]*disabled/);
  } finally {
    if (previousStorage === undefined) delete globalThis.localStorage;
    else globalThis.localStorage = previousStorage;
  }
  const { readFileSync } = await import("node:fs");
  const svelte = readFileSync(new URL("../src/parts/StartScreen.svelte", import.meta.url), "utf8");
  // Group headers open one group at a time; cards are keyed per card, not per folder.
  assert.match(svelte, /aria-expanded=\{group\.title === songsOpenGroup\}/);
  assert.match(svelte, /\{#each songsMatches as set \(songCardKey\(set\)\)\}/);
  assert.match(svelte, /query \? 120 : 50/);
});

test("the mapset panel gets a card's difficulties in name order, so its default reference is unchanged", async () => {
  // Cards list the shown difficulties first, easiest first; the panel defaults to the first osu! diff.
  const diffs = [
    { version: "Easy", path: "s/e.osu", matched: true },
    { version: "Insane", path: "s/i.osu", matched: true },
    { version: "Hard", path: "s/h.osu", matched: false },
  ];
  assert.deepEqual(intakeDifficulties(diffs).map(d => d.version), ["Easy", "Hard", "Insane"]);
  assert.deepEqual(diffs.map(d => d.version), ["Easy", "Insane", "Hard"], "the card's own list is not reordered");
  assert.deepEqual(intakeDifficulties(undefined), []);
  const { readFileSync } = await import("node:fs");
  const svelte = readFileSync(new URL("../src/parts/StartScreen.svelte", import.meta.url), "utf8");
  assert.doesNotMatch(svelte, /difficulties: set\.diffs \?\? \[\]/);
  assert.equal(svelte.match(/difficulties: intakeDifficulties\(set\.diffs\)/g)?.length, 4);
  // A dragged star handle snaps back to the clamped value.
  assert.match(svelte, /input\.value = String\(which === "min" \? next\.starsMin : next\.starsMax\);/);
});
