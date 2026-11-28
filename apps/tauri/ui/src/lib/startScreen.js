// Pure helpers for the editor's Start Screen (#home).

// "Artist - Title (Creator) [Difficulty].osu" gives the map name and "[Difficulty]"; other names show whole.
export function recentMapName(path) {
  const parts = String(path).split(/[\\/]/);
  const base = parts[parts.length - 1] ?? "";
  const file = base.replace(/\.(osu|osz)$/i, "");
  const match = /^(.+?)\s*\([^()]*\)\s*(\[[^\]]*\])$/.exec(file);
  return match ? [match[1], match[2]] : [file, ""];
}

export function isHitsoundVersion(version) {
  const v = String(version ?? "").trim().toLowerCase();
  return Boolean(
    v && (v.includes("hitsound") || v === "hs" || v.endsWith(" hs") || v.includes("[hs]"))
  );
}

export function songsSourceTooltip(source) {
  switch (source) {
    case "osu!.db":
      return "Indexed from osu! database";
    case "cache":
      return "Loaded from local Songs cache";
    case "folder-scan":
      return "Scanned from Songs folder";
    default:
      return "";
  }
}

export function recentItems(view) {
  const metaByPath = new Map((view?.recentMeta ?? []).map(entry => [entry.path, entry]));
  return (view?.recent ?? []).map(path => {
    const [name, difficulty] = recentMapName(path);
    const meta = metaByPath.get(path);
    if (!meta) return { path, name, difficulty };
    return {
      path,
      name,
      difficulty,
      backgroundUrl: meta.background || "",
      isHs: Boolean(meta.isHs),
    };
  });
}

export function recoveryState(view, scene) {
  if (scene || view?.hasDocument || !view?.recovery) {
    return { visible: false, error: "", offers: [] };
  }
  const error = view.recovery.error ?? "";
  const offers = (view.recovery.offers ?? []).map(offer => ({
    id: offer.id,
    name: offer.mapset + " [" + offer.difficulty + "]",
    createdText: new Date(offer.created_ms).toLocaleString(),
  }));
  return {
    visible: Boolean(error || offers.length),
    error,
    offers,
  };
}

export const SETUP_CHECKLIST_DISMISSED_KEY = "dawsu.setupChecklistDismissed";
export const PRACTICE_TRIED_KEY = "dawsu.practiceTried";

export function isSetupChecklistDismissed(storage) {
  try {
    return storage?.getItem?.(SETUP_CHECKLIST_DISMISSED_KEY) === "1";
  } catch {
    return false;
  }
}

export function dismissSetupChecklist(storage) {
  try {
    storage?.setItem?.(SETUP_CHECKLIST_DISMISSED_KEY, "1");
  } catch {
    // Ignore storage errors in restricted environments.
  }
}

export function isPracticeTried(storage) {
  try {
    return storage?.getItem?.(PRACTICE_TRIED_KEY) === "1";
  } catch {
    return false;
  }
}

export function markPracticeTried(storage) {
  try {
    storage?.setItem?.(PRACTICE_TRIED_KEY, "1");
  } catch {
    // Ignore storage errors in restricted environments.
  }
}

// Hide sets with no online beatmap set id: never-submitted test maps and local-only maps.
export const SONGS_HIDE_OFFLINE_KEY = "dawsu.songsHideOffline";

export function isSongsHideOffline(storage) {
  try {
    return storage?.getItem?.(SONGS_HIDE_OFFLINE_KEY) === "1";
  } catch {
    return false;
  }
}

export function setSongsHideOffline(storage, on) {
  try {
    storage?.setItem?.(SONGS_HIDE_OFFLINE_KEY, on ? "1" : "0");
  } catch {
    // Ignore storage errors in restricted environments.
  }
}

export function songsCountLabel(total, online, hideOffline) {
  const all = `${total.toLocaleString()} mapsets`;
  return hideOffline ? `${online.toLocaleString()} online of ${all}` : all;
}

export function isAudioOutputReady(outputDevice) {
  const name = String(outputDevice ?? "").trim();
  return Boolean(name) && name.toLowerCase() !== "audio unavailable";
}

export function setupChecklistState(view, dismissed = false, { practiceTried = false } = {}) {
  const hasAudioOutput = isAudioOutputReady(view?.outputDevice);
  const hasSongsFolder = Boolean(view?.songsFolder && String(view.songsFolder).trim());
  const hasShortcutStyle = Boolean(view?.keyPreset) && !view?.firstLaunch;
  const hasFirstMap =
    (view?.recent?.length ?? 0) > 0 || Boolean(view?.hasDocument) || Boolean(practiceTried);
  const steps = [
    {
      id: "audio",
      label: "Audio",
      done: hasAudioOutput,
      stateLabel: hasAudioOutput ? "Ready" : "Set output",
      detail: hasAudioOutput ? `Output: ${view.outputDevice}` : "Choose an audio output device",
      action: "audio",
    },
    {
      id: "songs-folder",
      label: "Songs folder",
      done: hasSongsFolder,
      stateLabel: hasSongsFolder ? "Set" : "Choose",
      detail: hasSongsFolder ? `Songs: ${view.songsFolder}` : "Point to your osu! Songs folder",
      action: "folders",
    },
    {
      id: "shortcut-style",
      label: "Shortcuts",
      done: hasShortcutStyle,
      stateLabel: hasShortcutStyle ? String(view.keyPreset) : "Choose",
      detail: hasShortcutStyle ? `Preset: ${view.keyPreset}` : "Pick osu! or DAW-like keys",
      action: "shortcuts",
    },
    {
      id: "first-map",
      label: "First map",
      done: hasFirstMap,
      stateLabel: hasFirstMap ? "Ready" : "Try practice",
      detail: hasFirstMap ? "Map opened" : "Open a map or try the bundled practice mapset",
      action: "tryPractice",
    },
  ];
  const completedCount = steps.filter(step => step.done).length;
  const allDone = completedCount === steps.length;
  return {
    visible: !dismissed && !allDone,
    allDone,
    completedCount,
    totalCount: steps.length,
    steps,
  };
}

// A Songs card lists at most a few difficulties; the mapset panel (intake) lists them all.
// Only the difficulties that pass the filters (`matched`) go on the card.
export const CARD_DIFF_LIMIT = 6;
export function cardDiffs(diffs, limit = CARD_DIFF_LIMIT) {
  const all = (Array.isArray(diffs) ? diffs : []).filter(d => d?.matched !== false);
  return { shown: all.slice(0, limit), hidden: Math.max(0, all.length - limit) };
}

// A split card (sorted or grouped by difficulty) shares its folder with the set's other cards.
export function songCardKey(set) {
  const first = (set?.diffs ?? []).find(d => d?.matched !== false);
  return `${set?.folder ?? ""}|${first?.path ?? ""}`;
}

// The mapset panel picks its default reference difficulty from the first in the list, so it
// gets the set's difficulties in name order, as before the filters, not in card order.
export function intakeDifficulties(diffs) {
  return [...(Array.isArray(diffs) ? diffs : [])].sort((a, b) => {
    const byName = String(a?.version ?? "").toLowerCase().localeCompare(String(b?.version ?? "").toLowerCase());
    return byName || String(a?.path ?? "").toLowerCase().localeCompare(String(b?.path ?? "").toLowerCase());
  });
}

export function starsText(stars) {
  const n = Number(stars);
  // Floored, not rounded, as osu!lazer shows it and as `stars=` compares it.
  return n > 0 ? `${(Math.floor(n * 100) / 100).toFixed(2)}★` : "";
}

// osu!lazer song select's Sort and Group menus, less what osu!stable data cannot back
// (ranked and submitted dates, favourites, mania key variants).
export const SORT_OPTIONS = [
  { value: "artist", label: "Artist" },
  { value: "author", label: "Mapper" },
  { value: "bpm", label: "BPM" },
  { value: "dateAdded", label: "Date added" },
  { value: "difficulty", label: "Difficulty" },
  { value: "lastPlayed", label: "Last played" },
  { value: "length", label: "Length" },
  { value: "source", label: "Source" },
  { value: "title", label: "Title" },
];
export const GROUP_OPTIONS = [
  { value: "none", label: "No groups" },
  { value: "artist", label: "Artist" },
  { value: "author", label: "Mapper" },
  { value: "bpm", label: "BPM" },
  { value: "collections", label: "Collections" },
  { value: "dateAdded", label: "Date added" },
  { value: "difficulty", label: "Difficulty" },
  { value: "lastPlayed", label: "Last played" },
  { value: "length", label: "Length" },
  { value: "myMaps", label: "My maps" },
  { value: "rankAchieved", label: "Rank achieved" },
  { value: "rankedStatus", label: "Ranked status" },
  { value: "source", label: "Source" },
  { value: "title", label: "Title" },
];
export const MODE_OPTIONS = [
  { value: "", label: "All modes" },
  { value: "0", label: "osu!" },
  { value: "1", label: "osu!taiko" },
  { value: "2", label: "osu!catch" },
  { value: "3", label: "osu!mania" },
];

// The star slider runs 0 to 10; the top stop (10.1, as in osu!lazer) means "no limit".
export const STARS_MAX = 10.1;
export const STARS_MIN_GAP = 0.1;
export const DEFAULT_SONGS_FILTERS = Object.freeze({
  sort: "artist",
  group: "none",
  mode: "",
  converts: true,
  collection: "",
  starsMin: 0,
  starsMax: STARS_MAX,
});
export const SONGS_FILTERS_KEY = "dawsu.songsFilters";

const known = (list, value, fallback) => (list.some(o => o.value === value) ? value : fallback);
const starValue = (value, fallback) => {
  const n = Number(value);
  return Number.isFinite(n) ? Math.round(Math.min(STARS_MAX, Math.max(0, n)) * 10) / 10 : fallback;
};

// Saved choices from older or newer builds, or a hand-edited value, fall back to the defaults.
export function normalizeSongsFilters(raw) {
  const f = raw && typeof raw === "object" ? raw : {};
  const d = DEFAULT_SONGS_FILTERS;
  let starsMin = starValue(f.starsMin, d.starsMin);
  let starsMax = starValue(f.starsMax, d.starsMax);
  // In tenths: 5.1 - 5 is a hair under 0.1 in floating point.
  if (Math.round((starsMax - starsMin) * 10) < 1) [starsMin, starsMax] = [d.starsMin, d.starsMax];
  return {
    sort: known(SORT_OPTIONS, f.sort, d.sort),
    group: known(GROUP_OPTIONS, f.group, d.group),
    mode: known(MODE_OPTIONS, String(f.mode ?? ""), d.mode),
    converts: typeof f.converts === "boolean" ? f.converts : d.converts,
    collection: typeof f.collection === "string" ? f.collection : d.collection,
    starsMin,
    starsMax,
  };
}

export function loadSongsFilters(storage) {
  try {
    return normalizeSongsFilters(JSON.parse(storage?.getItem?.(SONGS_FILTERS_KEY) ?? "null"));
  } catch {
    return { ...DEFAULT_SONGS_FILTERS };
  }
}

export function saveSongsFilters(storage, filters) {
  try {
    storage?.setItem?.(SONGS_FILTERS_KEY, JSON.stringify(normalizeSongsFilters(filters)));
  } catch {
    // Ignore storage errors in restricted environments.
  }
}

// Moving one star handle never pushes past the other: the gap stays at least 0.1.
export function setStarsBound(filters, which, value) {
  const v = starValue(value, which === "min" ? 0 : STARS_MAX);
  if (which === "min") {
    return { ...filters, starsMin: Math.min(v, Math.round((filters.starsMax - STARS_MIN_GAP) * 10) / 10) };
  }
  return { ...filters, starsMax: Math.max(v, Math.round((filters.starsMin + STARS_MIN_GAP) * 10) / 10) };
}

export function starsRangeLabel(filters) {
  const max = filters.starsMax >= STARS_MAX ? "no limit" : filters.starsMax.toFixed(1);
  return `${filters.starsMin.toFixed(1)} to ${max}`;
}

// The `filters` argument of songs_index_search. A slider at its end sends no bound.
export function songsFilterRequest(filters, openGroup = "") {
  const f = normalizeSongsFilters(filters);
  return {
    sort: f.sort,
    group: f.group,
    openGroup: f.group !== "none" && openGroup ? openGroup : null,
    mode: f.mode === "" ? null : Number(f.mode),
    converts: f.converts,
    collection: f.collection || null,
    starsMin: f.starsMin > 0 ? f.starsMin : null,
    starsMax: f.starsMax < STARS_MAX ? f.starsMax : null,
  };
}

// Plain names of the filters that can hide mapsets, for the empty list message.
export function activeSongsFilters(filters) {
  const f = normalizeSongsFilters(filters);
  const names = [];
  if (f.mode !== "") names.push(MODE_OPTIONS.find(o => o.value === f.mode).label);
  if (f.starsMin > 0 || f.starsMax < STARS_MAX) names.push(`stars ${starsRangeLabel(f)}`);
  if (f.collection) names.push(`collection "${f.collection}"`);
  if (f.group === "myMaps") names.push("My maps");
  return names;
}

const SKIPPED_WHY = {
  ranked: "ranked dates",
  created: "submitted dates",
  submitted: "submitted dates",
  divisor: "the beat divisor",
};

// Search keywords osu!stable cannot back, as one sentence for under the search box.
export function skippedKeywordsNote(skipped) {
  const keys = [...new Set(Array.isArray(skipped) ? skipped : [])].filter(k => SKIPPED_WHY[k]);
  if (!keys.length) return "";
  const what = [...new Set(keys.map(k => SKIPPED_WHY[k]))].join(" or ");
  return `Skipped ${keys.map(k => `${k}=`).join(", ")}: osu!stable does not store ${what}.`;
}
