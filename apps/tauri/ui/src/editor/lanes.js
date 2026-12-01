import { modals, openModal, registerModal } from "../lib/registry.js";
// Lane ordering, folders, numbered families, drum view, lane headers, and Mixer strip models.
import { laneSounds, mixSampleName, sampleFolderNames } from "./helpers.js";
import { cycleLaneColour } from "../lib/colour.js";
import {
  drumRowToMidiNote, previewDrumVst3Hit, readDrumVst3, sceneDrumHitsToNotes, syncDrumVst3Track,
  vst3InstrumentOptions, writeDrumVst3,
} from "../lib/drumVst3.js";

export function attachLanes(ctx) {
  const { env, state, dom } = ctx;
  const { $, makeButton, input, labeled, paragraph } = dom;
  const { invoke } = env.window.__TAURI__.core;

  function hydrateLaneLayout(layout) {
    state.orderedLaneKeys = [...layout?.lane_order ?? []];
    state.renamedLanes.clear();
    for (const [key, name] of Object.entries(layout?.lane_names ?? {})) state.renamedLanes.set(key, name);
    state.sampleFolderOrder = layout?.folder_order?.slice() ?? Object.keys(sampleFolderNames);
    state.collapsedFolders.clear();
    for (const group of layout?.collapsed_folders ?? []) state.collapsedFolders.add(group);
    state.laneColours.clear();
    for (const [key, colour] of Object.entries(layout?.lane_colours ?? {})) {
      if (/^#[\da-f]{6}$/i.test(colour)) state.laneColours.set(key, colour);
    }
    state.collapsedFamilies.clear();
    for (const family of layout?.collapsed_families ?? []) state.collapsedFamilies.add(family);
    state.groupBySampleSet = !layout?.plain_list;
  }

  function saveLaneLayout(persist = false) {
    const path = state.scene.path;
    const value = {
      folder_order: [...state.sampleFolderOrder],
      collapsed_folders: [...state.collapsedFolders],
      collapsed_families: [...state.collapsedFamilies],
      lane_colours: Object.fromEntries(state.laneColours),
      ...(state.renamedLanes.size ? { lane_names: Object.fromEntries(state.renamedLanes) } : {}),
      ...(state.orderedLaneKeys.length ? { lane_order: [...state.orderedLaneKeys] } : {}),
      ...(state.groupBySampleSet === false ? { plain_list: true } : {}),
    };
    state.layoutWrites++;
    ctx.run(async () => {
      try {
        if (path === state.scene?.path) await ctx.update({ kind: "lane_layout", path, persist, value }, false);
      } finally {
        state.layoutWrites--;
      }
    });
  }

  function reorderSampleFolder(from, to, after) {
    if (state.view.busy || state.drag || from === to ||
        !state.sampleFolderOrder.includes(from) || !state.sampleFolderOrder.includes(to)) return;
    state.sampleFolderOrder = state.sampleFolderOrder.filter(group => group !== from);
    state.sampleFolderOrder.splice(state.sampleFolderOrder.indexOf(to) + (after ? 1 : 0), 0, from);
    ctx.renderLanes();
    ctx.paintSoon();
    saveLaneLayout();
  }

  // A folder header row for the Svelte lane headers: count and used lanes, and the group's mix.
  function folderHeaderModel(group) {
    const rows = orderedLaneRows().filter(row => state.scene.lanes[row]?.group === group);
    const members = state.scene.lanes.filter(lane => lane.group === group);
    return {
      type: "folder", key: "folder:" + group, set: group, name: sampleFolderNames[group],
      count: rows.length, used: rows.filter(row => state.scene.lanes[row].hitCount > 0).length,
      collapsed: state.collapsedFolders.has(group),
      muted: members.every(lane => lane.muted), solo: members.every(lane => lane.solo),
    };
  }

  function laneDisplayName(lane) {
    return state.renamedLanes.get(lane?.colourKey) ?? lane?.name ?? "";
  }

  // A set lane reads as its sound ("Clap", or "Clap 2" for a numbered layer) with the set as a tag;
  // the skin's default sample adds "skin" to the tag. A map file lane keeps its file name and the tag "File".
  function laneSound(lane) {
    const mix = mixSampleName(lane?.name);
    if (!lane?.group && mix) return { name: mix, set: "Mix", icon: "file" };
    if (!lane?.group) return { name: lane?.name ?? "", set: "File", icon: "file" };
    const set = lane.group[0].toUpperCase() + lane.group.slice(1) + (lane.index === 0 ? " · skin" : "");
    const [sound, icon] = laneSounds[lane.family?.slice(lane.family.indexOf("-") + 1)] ?? [];
    return sound ? { name: sound + (lane.index > 1 ? " " + lane.index : ""), set, icon }
      : { name: lane.name, set, icon: "file" };
  }

  // The lane's name in the Inspector and the lane filter: "Soft Clap", or the mapper's own name.
  function laneTitle(lane) {
    if (!lane || state.renamedLanes.has(lane.colourKey)) return laneDisplayName(lane);
    const { name } = laneSound(lane);
    return lane.group ? lane.group[0].toUpperCase() + lane.group.slice(1) + " " + name : name;
  }

  // The saved order: the editor's lane order, sorted by the mapper's lane moves. A move edits this
  // order only; the family order below is for display and is never saved.
  function savedLaneRows() {
    const rows = state.scene.laneOrder ?? state.scene.lanes.map((_, row) => row);
    if (!state.orderedLaneKeys.length) return rows;
    const rank = new Map(state.orderedLaneKeys.map((key, index) => [key, index]));
    const position = row => rank.get(state.scene.lanes[row].colourKey) ?? rank.size;
    return [...rows].sort((left, right) => position(left) - position(right));
  }

  function orderedLaneRows() {
    return familyOrder(savedLaneRows());
  }

  // A family's main lane: the lane at custom index 1, else its skin sample (index 0), among rows.
  function familyMains(rows) {
    const mains = new Map();
    for (const row of rows) {
      const { family, index } = state.scene.lanes[row] ?? {};
      if (family != null && (index === 1 || (index === 0 && !mains.has(family)))) mains.set(family, row);
    }
    return mains;
  }

  // Numbered layers sit directly under their main lane, by number; without a main lane they stay
  // ordinary lanes where they are. main.rs's family_order does the same.
  function familyOrder(rows) {
    const mains = familyMains(rows);
    const layers = new Map();
    for (const row of rows) {
      const main = mains.get(state.scene.lanes[row]?.family);
      if (main === undefined || main === row) continue;
      if (!layers.has(main)) layers.set(main, []);
      layers.get(main).push(row);
    }
    const children = new Set([...layers.values()].flat());
    const byNumber = (left, right) => state.scene.lanes[left].index - state.scene.lanes[right].index || left - right;
    return rows.flatMap(row => children.has(row) ? [] : [row, ...(layers.get(row)?.sort(byNumber) ?? [])]);
  }

  function adjacentLaneForMove(row, direction) {
    if (state.view.drumView?.enabled || !state.scene?.lanes[row]?.colourKey || state.familyLayers.has(row)) return null;
    // A main lane moves with its layers, past the next lane or family; a layer keeps its place by number.
    const units = state.laneRows.filter(candidate => typeof candidate !== "number" || !state.familyLayers.has(candidate));
    const position = units.indexOf(row);
    if (position < 0) return null;
    const adjacent = units[position + direction];
    return typeof adjacent === "number" && state.scene.lanes[adjacent].colourKey &&
      state.scene.lanes[adjacent].group === state.scene.lanes[row].group ? adjacent : null;
  }

  function moveLane(row, direction) {
    const adjacent = adjacentLaneForMove(row, direction);
    if (adjacent === null || state.view.busy || state.drag) return;
    const rows = savedLaneRows().filter(candidate => candidate !== row);
    rows.splice(rows.indexOf(adjacent) + (direction > 0 ? 1 : 0), 0, row);
    const present = new Set(rows.map(candidate => state.scene.lanes[candidate].colourKey));
    state.orderedLaneKeys = [...rows.map(candidate => state.scene.lanes[candidate].colourKey),
      ...state.orderedLaneKeys.filter(key => !present.has(key))];
    refreshLanePresentation();
  }

  function renameLane(row) {
    const lane = state.scene?.lanes[row];
    if (!lane?.colourKey || state.view.busy || state.drag || state.view.drumView?.enabled) return;
    const path = state.scene.path;
    const field = input("text", state.renamedLanes.get(lane.colourKey) ?? "", "", "");
    field.placeholder = lane.name;
    field.maxLength = 120;
    const apply = () => {
      if (state.view.busy || state.scene?.path !== path ||
          !state.scene.lanes.some(item => item.colourKey === lane.colourKey)) return;
      const name = field.value.trim();
      if (name && name !== lane.name) state.renamedLanes.set(lane.colourKey, name);
      else state.renamedLanes.delete(lane.colourKey);
      ctx.closeModal();
      refreshLanePresentation();
    };
    field.addEventListener("keydown", event => {
      if (event.key === "Enter" && !event.isComposing) {
        event.preventDefault();
        apply();
      }
    });
    ctx.modal("rename-lane", "Rename lane", [labeled("Display name", field),
      paragraph("Leave blank to restore the sample name.")],
      [["Cancel", () => ctx.closeModal()], ["Rename", apply, true]]);
    field.focus();
    // A lane renamed before opens with its name selected: typing replaces it.
    field.select();
  }

  function refreshLanePresentation() {
    ctx.renderLanes();
    ctx.renderActiveLane();
    ctx.paintSoon();
    saveLaneLayout(true);
  }

  function groupedLaneRows(eligible) {
    const families = new Map();
    for (const row of eligible) {
      const family = state.scene.lanes[row].family;
      if (family == null) continue;
      if (!families.has(family)) families.set(family, []);
      families.get(family).push(row);
    }
    // A family folds only under a shown main lane, so a fold never hides a layer whose main lane is
    // removed, filtered out or unused.
    const mains = familyMains(eligible);
    for (const [family, rows] of families) {
      const parent = mains.get(family);
      if (rows.length < 2 || parent === undefined) continue;
      state.familyParents.set(parent, family);
      for (const row of rows) {
        if (row === parent) continue;
        state.familyLayers.set(row, parent);
        if (state.collapsedFamilies.has(family)) state.previewParents.set(row, parent);
      }
    }

    if (state.groupBySampleSet === false) {
      state.laneRows = eligible.filter(row => !state.previewParents.has(row));
      return;
    }
    const rowsByFolder = new Map(state.sampleFolderOrder.map(group => [group, []]));
    const looseRows = [];
    for (const row of eligible) {
      const entries = rowsByFolder.get(state.scene.lanes[row].group) ?? looseRows;
      entries.push(row);
    }
    state.laneRows = [];
    for (const [group, rows] of rowsByFolder) {
      if (!rows.length) continue;
      state.laneRows.push(group);
      if (state.collapsedFolders.has(group)) {
        for (const row of rows) state.previewParents.set(row, group);
      } else {
        state.laneRows.push(...rows.filter(row => !state.previewParents.has(row)));
      }
    }
    state.laneRows.push(...looseRows.filter(row => !state.previewParents.has(row)));
  }

  function renderLanes() {
    const filter = state.laneFilterText.trim().toLowerCase();
    state.familyParents = new Map();
    state.familyLayers = new Map();
    state.previewParents = new Map();
    state.drumRowMembers = new Map();
    state.drumRowByMember = new Map();
    let drumNames = [];
    let drumRowIndices = [];
    const entryMembers = entry => {
      if (typeof entry?.row !== "number") return [];
      const raw = Array.isArray(entry.rows) && entry.rows.length ? entry.rows : [entry.row];
      const uniq = [];
      for (const r of raw) {
        if (typeof r === "number" && !uniq.includes(r)) uniq.push(r);
      }
      return uniq.length ? uniq : [entry.row];
    };
    const eligible = (row, alias, members = null) => {
      const candidates = members?.length ? members : [row];
      if (state.usedLaneKeys !== null && !candidates.some(r => {
        const lane = state.scene.lanes[r];
        return lane && state.usedLaneKeys.has(lane.key);
      })) return false;
      if (!filter) return true;
      return Boolean(alias?.toLowerCase().includes(filter)) || candidates.some(r => {
        const lane = state.scene.lanes[r];
        return [laneDisplayName(lane), laneTitle(lane), lane?.name, lane?.sample]
          .some(name => name?.toLowerCase().includes(filter));
      });
    };
    if (state.view.drumView?.enabled && state.scene.drumRows) {
      const rows = state.scene.drumRows.filter(entry => eligible(entry.row, entry.name, entryMembers(entry)));
      state.laneRows = rows.map(({ row }) => row);
      drumNames = rows.map(({ name }) => name);
      drumRowIndices = rows.map(({ drumRowIndex }) => drumRowIndex ?? null);
      for (const entry of rows) {
        if (typeof entry.row !== "number") continue;
        const members = entryMembers(entry);
        if (!state.drumRowMembers.has(entry.row)) state.drumRowMembers.set(entry.row, members);
        for (const m of members) {
          if (!state.drumRowByMember.has(m)) state.drumRowByMember.set(m, entry.row);
        }
      }
    } else {
      groupedLaneRows(orderedLaneRows().filter(row => eligible(row)));
    }
    state.lanePositions = new Map();
    state.laneVisualPositions = new Map();
    for (const [position, row] of state.laneRows.entries()) {
      if (!state.lanePositions.has(row)) state.lanePositions.set(row, position);
      if (typeof row !== "number") continue;
      const members = state.drumRowMembers.get(row) ?? [row];
      for (const m of members) {
        if (!state.lanePositions.has(m)) state.lanePositions.set(m, position);
        if (!state.laneVisualPositions.has(m)) state.laneVisualPositions.set(m, []);
        const vis = state.laneVisualPositions.get(m);
        if (!vis.includes(position)) vis.push(position);
      }
    }
    const lanePanel = $("lanes");
    const nextRowHeight = state.scene.rowHeight + "px";
    if (lanePanel.dataset.rowHeight !== nextRowHeight) {
      lanePanel.dataset.rowHeight = nextRowHeight;
      lanePanel.style.setProperty("--lane-row-height", nextRowHeight);
    }
    // Lane headers display whether a lane has hits (for folder used counts), not raw hitCount or gain.
    const laneHeaderProjection = state.scene.lanes.map(l => l ? [
      l.key, l.colourKey, l.name, l.sample, l.group, l.index, l.family,
      l.muted, l.solo, l.canAddLayer, l.canDelete, l.vstRouted, l.vstBypassed, l.hitCount > 0,
    ] : null);
    const laneKey = JSON.stringify([state.laneRows, drumNames, [...state.drumRowMembers], laneHeaderProjection, state.view.activeLane, [...state.selectionLaneKeys],
      [...state.familyParents], state.view.panels?.laneNames !== false, state.showLaneInfo, [...state.laneColours], [...state.renamedLanes], !!state.view.busy,
      !!state.view.drumView?.enabled, state.view.drumView?.name ?? null, state.groupBySampleSet !== false, state.scene.rowHeight >= 40]);
    if (lanePanel.dataset.state !== laneKey) {
      lanePanel.dataset.state = laneKey;
      state.laneHeaders = laneHeaderModel(drumNames, drumRowIndices);
      try { ctx.ui()?.lanes?.(state.laneHeaders); } catch (error) { (env.console ?? console).error(error); }
    }
    const strips = mixerModel();
    const key = JSON.stringify(strips);
    if (key !== state.mixerKey) {
      state.mixerKey = key;
      state.mixerStrips = strips;
      try { ctx.ui()?.mixer?.(state.mixerStrips); } catch (error) { (env.console ?? console).error(error); }
    }
  }

  function currentMixer() {
    return state.mixerStrips;
  }

  function mixerModel() {
    const numbers = new Map(orderedLaneRows().map((row, index) => [row, index + 1]));
    const isSecondaryMerged = row => state.drumRowByMember.has(row) && state.drumRowByMember.get(row) !== row;
    const used = [...numbers.keys()].filter(row => {
      if (isSecondaryMerged(row)) return false;
      const members = state.drumRowMembers.get(row) ?? [row];
      return members.some(m => state.scene.lanes[m]?.hitCount > 0);
    });
    const inFolder = new Set(state.sampleFolderOrder);
    const rows = [...state.sampleFolderOrder.flatMap(group => used.filter(row => state.scene.lanes[row].group === group)),
      ...used.filter(row => !inFolder.has(state.scene.lanes[row].group))];
    const anySolo = state.scene.lanes.some(lane => lane?.solo);
    // The drum view numbers its rows by drum: a strip takes its drum row's number and name, or no
    // number when no drum row shows the lane.
    const drumRows = state.view.drumView?.enabled ? new Map() : null;
    for (const header of drumRows ? state.laneHeaders.rows : []) {
      if (header.type === "lane" && !drumRows.has(header.row)) drumRows.set(header.row, header);
    }
    return rows.map(row => {
      const lane = state.scene.lanes[row];
      const sound = laneSound(lane);
      const drum = drumRows?.get(row);
      const members = state.view.drumView?.enabled ? (state.drumRowMembers.get(row) ?? [row]) : [row];
      const memberLanes = members.map(m => state.scene.lanes[m]).filter(Boolean);
      const colour = memberLanes.map(l => state.laneColours.get(l.colourKey)).find(Boolean) ?? null;
      const muted = memberLanes.length > 0 && memberLanes.every(l => l.muted);
      const solo = memberLanes.some(l => l.solo);
      return {
        key: "lane:" + row, row, number: drumRows ? drum?.number ?? "" : numbers.get(row),
        name: drum?.name ?? (state.renamedLanes.has(lane.colourKey) ? laneDisplayName(lane) : sound.name),
        set: sound.set, icon: sound.icon,
        // Yoge, 2026-11-20 (ADR 0068): a lane is grey unless the mapper picked a colour.
        colour,
        selected: memberLanes.some(l => state.selectionLaneKeys.has(l.key)), muted, solo,
        gain: typeof lane.gain === "number" ? lane.gain : 1,
        quiet: muted || (anySolo && !solo),
        ...(members.length > 1 ? { memberRows: members } : {}),
      };
    });
  }

  function currentLaneHeaders() {
    return state.laneHeaders;
  }

  function laneHeaderModel(drumNames, drumRowIndices = []) {
    const drum = !!state.view.drumView?.enabled;
    const numbers = new Map(orderedLaneRows().map((row, index) => [row, index + 1]));
    const anySolo = state.scene.lanes.some(lane => lane?.solo);
    const rows = state.laneRows.map((row, position) => {
      if (typeof row === "string") return folderHeaderModel(row);
      if (row === null) {
        return {
          type: "drum",
          key: "drum:" + position,
          name: drumNames[position],
          title: drumNames[position] + " · Unassigned",
          drumRowIndex: drumRowIndices[position] ?? null,
        };
      }
      const lane = state.scene.lanes[row];
      const members = drum ? (state.drumRowMembers.get(row) ?? [row]) : [row];
      const memberLanes = members.map(m => state.scene.lanes[m]).filter(Boolean);
      const displayName = drumNames[position] ?? laneDisplayName(lane);
      const label = state.showLaneInfo && lane.index != null
        ? displayName + (lane.index === 0 ? " (skin)" : " (idx " + lane.index + ")")
        : displayName;
      const mergedSuffix = members.length > 1
        ? ` (+${members.length - 1} identical ${members.length === 2 ? "lane" : "lanes"})`
        : "";
      const sound = laneSound(lane);
      const family = state.familyParents.get(row);
      const collapsed = state.collapsedFamilies.has(family);
      const rowMuted = memberLanes.length > 0 && memberLanes.every(l => l.muted);
      const rowSolo = memberLanes.some(l => l.solo);
      const vstRouted = memberLanes.some(l => l.vstRouted);
      const vstBypassed = !vstRouted && memberLanes.some(l => l.vstBypassed);
      return {
        type: "lane", key: drum ? "drum:" + position : "lane:" + row, row,
        number: drum ? position + 1 : numbers.get(row),
        name: !state.showLaneInfo && !drum && !state.renamedLanes.has(lane.colourKey) ? sound.name : label, label, display: displayName,
        ...(state.scene.rowHeight >= 40 && !drum && lane.sample && lane.sample !== sound.name ? { caption: lane.sample } : {}),
        title: (lane.sample ?? label) + mergedSuffix + ". Click to select and audition; Ctrl/Cmd toggles; Shift selects a range",
        tag: drum ? null : sound.set, icon: sound.icon,
        // Yoge, 2026-11-20 (ADR 0068): a lane is grey unless the mapper picked a colour.
        colour: state.laneColours.get(lane.colourKey) ?? null,
        folder: !drum && lane.group ? lane.group : null,
        active: members.includes(state.view.activeLane), selected: memberLanes.some(l => state.selectionLaneKeys.has(l.key)),
        muted: rowMuted, solo: rowSolo, quiet: rowMuted || (anySolo && !rowSolo),
        layer: !drum && state.familyLayers.has(row),
        family: family == null ? null : { collapsed, label: (collapsed ? "Expand " : "Collapse ") + lane.name + " layers" },
        // The drum view adds no lanes (vault rule) and removes none.
        addLayer: !drum && lane.canAddLayer ? "Add numbered " + lane.name + " layer" : null,
        remove: drum ? null : { label: "Remove " + (state.renamedLanes.has(lane.colourKey) ? displayName : sound.name), disabled: !lane.canDelete },
        ...(vstRouted ? { vstRouted: true } : {}),
        ...(vstBypassed ? { vstBypassed: true } : {}),
        ...(drum ? { drumRowIndex: drumRowIndices[position] ?? null } : {}),
        ...(members.length > 1 ? { memberRows: members } : {}),
      };
    });
    const visibleSet = new Set(state.scene.laneOrder ?? state.scene.lanes.map((_, idx) => idx));
    const hiddenSkinCount = state.scene.lanes.reduce((count, lane, idx) => (
      !visibleSet.has(idx) && lane?.index === 0 && lane?.group ? count + 1 : count
    ), 0);
    return {
      names: state.view.panels?.laneNames !== false,
      busy: !!state.view.busy,
      drum,
      drumName: drum ? state.view.drumView?.name ?? null : null,
      hiddenSkinCount,
      groupBySampleSet: state.groupBySampleSet !== false,
      rows,
    };
  }

  // Every click on a lane or folder header comes back here from the Svelte part.
  function laneHeaderAction(kind, ...args) {
    if (!state.scene || state.view.busy || state.drag) return;
    switch (kind) {
      case "select": {
        const [row, event = {}] = args;
        selectVolumeLane(row, event);
        if (!event.ctrlKey && !event.metaKey && !event.shiftKey) ctx.act({ kind: "lane", row, operation: "audition" });
        break;
      }
      case "mix":
        mixSelectedLanes(args[0], args[1]);
        break;
      case "family": {
        const family = state.familyParents.get(args[0]);
        if (family == null) return;
        if (!state.collapsedFamilies.delete(family)) state.collapsedFamilies.add(family);
        ctx.renderLanes();
        ctx.paintSoon();
        saveLaneLayout();
        break;
      }
      case "folder": {
        const [group] = args;
        if (!state.collapsedFolders.delete(group)) state.collapsedFolders.add(group);
        ctx.renderLanes();
        ctx.paintSoon();
        saveLaneLayout();
        break;
      }
      case "folderMix":
        ctx.act({ kind: "group_mix", set: args[0], operation: args[1] });
        break;
      case "folderMove":
        reorderSampleFolder(...args);
        break;
      case "folderStep": {
        const [group, after] = args;
        const headers = state.laneRows.filter(row => typeof row === "string");
        const next = headers[headers.indexOf(group) + (after ? 1 : -1)];
        if (next) reorderSampleFolder(group, next, after);
        break;
      }
      case "addLayer":
        // The editor takes the next free number. A removed layer keeps its file in the mapset, so +
        // never reuses its number (safe: nothing is overwritten).
        if (!state.view.drumView?.enabled) ctx.act({ kind: "lane", row: args[0], operation: "add_layer" });
        break;
      case "remove": {
        // One undo step takes the lane and its hits; Undo brings both back, so there is no question
        // first. Presses while a removal is on its way are ignored.
        const lane = state.scene.lanes[args[0]];
        if (!lane?.canDelete || state.view.drumView?.enabled || state.laneRemoving) return;
        state.laneRemoving = true;
        ctx.act({ kind: "delete_lane", target: { map: state.scene.path, lane: lane.sourceKey }, revision: state.scene.laneRevision })
          .finally(() => { state.laneRemoving = false; });
        break;
      }
      case "toggleVst": {
        const [row] = args;
        if (typeof row !== "number") return;
        ctx.run(async () => {
          await invoke("drum_vst_action", { payload: { kind: "toggle_lane", row } });
          await ctx.update(null, true);
        });
        break;
      }
      case "showDefaultSkinLanes": {
        ctx.act({ kind: "show_default_skin_lanes", map: state.scene.path });
        break;
      }
      case "togglePlainList": {
        state.groupBySampleSet = state.groupBySampleSet === false;
        ctx.ui()?.laneOptions?.(state.usedLaneKeys !== null, state.laneFilterText, state.groupBySampleSet);
        ctx.renderLanes();
        ctx.paintSoon();
        saveLaneLayout(true);
        break;
      }
      case "cycleColour": {
        const [row, direction] = args;
        const lane = state.scene.lanes[row];
        if (!lane?.colourKey || !direction) return;
        const before = state.laneColours.get(lane.colourKey) ?? null;
        const after = cycleLaneColour(before, direction);
        if (before === after) return;
        const historyPos = state.scene?.history?.position ?? 0;
        const now = env.Date?.now?.() ?? Date.now();
        const top = state.laneColourUndo[state.laneColourUndo.length - 1];
        if (top && top.fromWheel && top.key === lane.colourKey && top.historyPos === historyPos && now - top.at <= 600) {
          top.after = after;
          top.at = now;
          if (top.before === top.after) state.laneColourUndo.pop();
        } else {
          state.laneColourUndo.push({
            key: lane.colourKey,
            before,
            after,
            historyPos,
            fromWheel: true,
            at: now,
          });
        }
        state.laneColourRedo = [];
        if (after) state.laneColours.set(lane.colourKey, after);
        else state.laneColours.delete(lane.colourKey);
        ctx.renderActiveLane();
        ctx.renderLanes();
        ctx.paintSoon();
        saveLaneLayout(true);
        break;
      }
    }
  }

  function mixSelectedLanes(row, operation) {
    const lane = state.scene?.lanes[row];
    if (!lane || state.view.busy || state.drag) return;
    const members = state.drumRowMembers?.get(state.drumRowByMember?.get(row) ?? row) ?? [row];
    const memberKeys = members.map(m => state.scene.lanes[m]?.key).filter(Boolean);
    if (!memberKeys.some(k => state.selectionLaneKeys.has(k))) selectVolumeLane(row, {});
    const lanes = state.scene.lanes.filter(item => state.selectionLaneKeys.has(item.key)).map(item => item.sourceKey);
    ctx.act({ kind: "lane_selection_mix", target: { map: state.scene.path, lane: lane.sourceKey }, operation, lanes });
  }

  // The Inspector's line under Change volume.
  function volumeScopeHint() {
    const mode = state.selectionVolumeScope ?? (state.selectionLanesOnly ? "selected" : "hits");
    if (mode === "selected") {
      return state.selectionLaneKeys.size ? "Changes selected lanes at the selected times." : "Select lanes to change their volume.";
    }
    if (mode === "all") return "Changes all sounds at the selected times.";
    return "Changes only the selected hits.";
  }

  function updateVolumeScope() {
    ctx.renderSelection();
    if (state.scene) {
      const mode = state.selectionVolumeScope ?? (state.selectionLanesOnly ? "selected" : "hits");
      const lanes = mode === "selected" ? [...state.selectionLaneKeys] : null;
      ctx.act({ kind: "volume_scope", path: state.scene.path, mode, lanes }, false);
    }
  }

  function selectVolumeLane(row, event) {
    const expandRow = r => state.drumRowMembers?.get(state.drumRowByMember?.get(r) ?? r) ?? [r];
    const members = expandRow(row);
    const rowKeys = members.map(r => state.scene.lanes[r]?.key).filter(Boolean);
    const key = state.scene.lanes[row].key;
    const toggle = !!(event.ctrlKey || event.metaKey);
    const activeMembers = state.view.activeLane != null ? expandRow(state.view.activeLane) : [];
    const activeKeys = activeMembers.map(r => state.scene.lanes[r]?.key).filter(Boolean);
    const activeKey = state.view.activeLane != null ? state.scene.lanes[state.view.activeLane]?.key ?? null : null;
    if (!toggle) state.selectionLaneKeys.clear();
    else if (state.selectionLaneKeys.size === 0 && activeKeys.length > 0) {
      for (const ak of activeKeys) state.selectionLaneKeys.add(ak);
    }
    const visibleRowNums = event.shiftKey ? state.laneRows.filter(item => typeof item === "number") : [];
    const visible = visibleRowNums.map(item => state.scene.lanes[item]?.key);
    const primaryOfKey = new Map();
    for (const r of visibleRowNums) {
      for (const m of expandRow(r)) {
        const mk = state.scene.lanes[m]?.key;
        if (mk && !primaryOfKey.has(mk)) primaryOfKey.set(mk, state.scene.lanes[r]?.key);
      }
    }
    const anchorRaw = state.selectionLaneAnchor ?? activeKey;
    const anchor = primaryOfKey.get(anchorRaw) ?? anchorRaw;
    const targetVisKey = primaryOfKey.get(key) ?? key;
    const start = visible.indexOf(anchor);
    const end = visible.indexOf(targetVisKey);
    if (start >= 0 && end >= 0) {
      for (const visRow of visibleRowNums.slice(Math.min(start, end), Math.max(start, end) + 1)) {
        for (const m of expandRow(visRow)) {
          const mk = state.scene.lanes[m]?.key;
          if (mk) state.selectionLaneKeys.add(mk);
        }
      }
      state.selectionLaneAnchor = anchor;
    } else {
      const allSelected = rowKeys.length > 0 && rowKeys.every(k => state.selectionLaneKeys.has(k));
      if (toggle && allSelected) {
        for (const k of rowKeys) state.selectionLaneKeys.delete(k);
      } else {
        for (const k of rowKeys) state.selectionLaneKeys.add(k);
      }
      state.selectionLaneAnchor = key;
    }
    if (state.selectionVolumeScope === "selected" || state.selectionLanesOnly) updateVolumeScope();
    ctx.renderLanes();
    ctx.paintSoon();
  }

  function requestDrumMap() {
    if (!state.scene || state.view.busy || state.drag) return;
    const map = state.scene.path;
    ctx.run(async () => {
      if (state.scene?.path !== map || state.view.busy || state.drag) return;
      const next = await invoke("pick_drum_map", { map });
      if (next) ctx.show(next);
    });
  }

  function setDrumView(on) {
    const map = state.scene.path;
    ctx.run(async () => {
      if (state.scene?.path === map && !state.view.busy && !state.drag) ctx.show(await invoke("set_drum_view", { map, on }));
    });
  }

  // One Drum Map Setup action from outside the dialog (the lane column's Hide unassigned switch).
  function drumMapAction(action) {
    if (!state.scene || state.view.busy || state.drag || !state.view.drumView) return;
    const map = state.scene.path;
    ctx.run(async () => {
      if (state.scene?.path !== map || state.view.busy || state.drag) return;
      const next = await invoke("drum_map_action", { map, action });
      if (next) ctx.show(next);
    });
  }

  function openDrumMapSetup(focusRowIndex = null) {
    if (!state.scene || state.view.busy || state.drag || !state.view.drumView) return;
    const map = state.scene.path;
    const drumView = state.view.drumView;
    const OptionCtor = env.Option ?? Option;

    // 1. Built-in preset switcher + Open .dawsudrum file… button.
    const presetSelect = env.document.createElement("select");
    presetSelect.setAttribute("aria-label", "Drum map preset");
    const presets = drumView.presets ?? [];
    const activePreset = drumView.name ?? "";
    if (activePreset && !presets.includes(activePreset)) {
      const custom = new OptionCtor(activePreset + " (custom file)", "");
      custom.disabled = true;
      presetSelect.append(custom);
    }
    presetSelect.append(...presets.map(name => new OptionCtor(name, name)));
    presetSelect.value = presets.includes(activePreset) ? activePreset : "";
    // Sends one Drum Map Setup action; a change to the rows reopens the dialog on the new rows.
    const stale = () => state.scene?.path !== map || state.view.busy || state.drag;
    function drumAction(action, reopen = true, focusRow = null) {
      if (stale()) return;
      ctx.run(async () => {
        if (stale()) return;
        const next = await invoke("drum_map_action", { map, action });
        if (!next) return;
        ctx.show(next);
        if (reopen && state.modalKind === "drum-map-setup") {
          ctx.closeModal();
          openDrumMapSetup(focusRow);
        }
      });
    }
    presetSelect.addEventListener("change", () => {
      const name = presetSelect.value;
      if (name) drumAction({ kind: "load_builtin", name });
    });

    const openFile = makeButton("Open .dawsudrum file…", () => {
      if (state.scene?.path !== map || state.view.busy || state.drag) return;
      ctx.run(async () => {
        if (state.scene?.path !== map || state.view.busy || state.drag) return;
        const next = await invoke("pick_drum_map", { map });
        if (next) {
          ctx.show(next);
          if (state.modalKind === "drum-map-setup") {
            ctx.closeModal();
            openDrumMapSetup();
          }
        }
      });
    });

    const presetBar = env.document.createElement("div");
    presetBar.className = "row";
    presetBar.style.display = "flex";
    presetBar.style.alignItems = "center";
    presetBar.style.gap = "8px";
    presetSelect.style.flex = "1 1 auto";
    presetBar.append(presetSelect, openFile);

    // 2. Mapset sample lane choices for the row dropdowns.
    const laneChoices = (drumView.lanes ?? []).map(item => {
      const sceneLane = state.scene.lanes?.find(l => l.sourceKey === item.sceneKey || l.key === item.sceneKey);
      const label = sceneLane
        ? laneTitle(sceneLane) + (sceneLane.sample && !laneTitle(sceneLane).includes(sceneLane.sample) ? " (" + sceneLane.sample + ")" : "")
        : item.name;
      return { key: item.key, label };
    });

    // 3. Scrollable list of drum kit rows.
    const list = env.document.createElement("div");
    list.style.display = "flex";
    list.style.flexDirection = "column";
    list.style.gap = "6px";
    list.style.maxHeight = "340px";
    list.style.overflowY = "auto";
    list.style.marginTop = "8px";

    let focusedSelect = null;
    const rows = drumView.rows ?? [];
    const moveRow = (from, to) => {
      if (to < 0 || to >= rows.length || from === to) return;
      drumAction({ kind: "move_row", from_index: from, to_index: to }, true, to);
    };
    let dragFrom = null;
    for (const row of rows) {
      const line = env.document.createElement("div");
      line.className = "row drum-setup-line";
      line.style.display = "flex";
      line.style.alignItems = "center";
      line.style.justifyContent = "space-between";
      line.style.gap = "8px";
      // Drag a row onto another to put it there; the arrow buttons do the same from the keyboard.
      line.draggable = true;
      line.addEventListener("dragstart", (event) => {
        dragFrom = row.index;
        if (event?.dataTransfer) event.dataTransfer.effectAllowed = "move";
      });
      line.addEventListener("dragover", (event) => {
        if (dragFrom !== null) event?.preventDefault?.();
      });
      line.addEventListener("drop", (event) => {
        event?.preventDefault?.();
        const from = dragFrom;
        dragFrom = null;
        if (from !== null) moveRow(from, row.index);
      });
      line.addEventListener("dragend", () => { dragFrom = null; });

      const label = env.document.createElement("span");
      label.textContent = row.name;
      // Grows but never shrinks below its text: a "+2 merged" badge squeezed "Kick" to "Kic / k".
      label.style.flex = "1 0 auto";
      // Unassigned rows stay readable: a muted colour, never a faded smudge.
      if (!row.assigned) label.style.color = "var(--editor-secondary)";

      const hasExplicitNote = Number.isInteger(row.midiNote);
      const midiNote = hasExplicitNote ? row.midiNote : drumRowToMidiNote(row);
      const midiInput = env.document.createElement("input");
      midiInput.type = "number";
      midiInput.min = "0";
      midiInput.max = "127";
      midiInput.placeholder = String(midiNote);
      midiInput.value = hasExplicitNote ? String(row.midiNote) : "";
      midiInput.setAttribute("aria-label", "MIDI note for " + row.name);
      midiInput.title = "MIDI note 0–127 (clear to stay on sample playback)";
      midiInput.style.width = "54px";
      midiInput.addEventListener("change", () => {
        const raw = midiInput.value.trim();
        const nextNote = raw === "" ? null : Math.max(0, Math.min(127, Math.round(Number(raw))));
        drumAction({ kind: "set_midi_note", row_index: row.index, midi_note: Number.isFinite(nextNote) ? nextNote : null }, false);
      });

      const midiBadge = makeButton("▶ " + midiNote, () => {
        if (!state.view.drumVst?.loaded || !state.view.drumVst?.enabled) return;
        ctx.run(async () => {
          await invoke("drum_vst_action", { payload: { kind: "preview_note", note: midiNote, velocity: 100 } });
        });
      });
      midiBadge.title = "Audition MIDI note " + midiNote + " on the live Drum VST3";
      midiBadge.style.fontSize = "11px";
      midiBadge.style.padding = "2px 6px";
      midiBadge.style.minWidth = "48px";
      midiBadge.style.opacity = state.view.drumVst?.loaded && state.view.drumVst?.enabled ? "1" : "0.55";

      const select = env.document.createElement("select");
      select.setAttribute("aria-label", "Sample lane for " + row.name);
      select.style.minWidth = "290px"; // "Normal Normal (normal-hitnormal.wav)" in full
      select.append(
        new OptionCtor("Unassigned", ""),
        ...laneChoices.map(choice => new OptionCtor(choice.label, choice.key)),
      );
      const matched = row.assigned && row.laneKey && laneChoices.some(choice => choice.key === row.laneKey);
      select.value = matched ? row.laneKey : "";
      select.addEventListener("change", () => {
        drumAction({ kind: "assign_row", row_index: row.index, lane_key: select.value || null }, false);
      });

      const up = makeButton("↑", () => moveRow(row.index, row.index - 1));
      up.title = "Move up";
      up.setAttribute("aria-label", "Move " + row.name + " up");
      up.disabled = row.index === 0;
      const down = makeButton("↓", () => moveRow(row.index, row.index + 1));
      down.title = "Move down";
      down.setAttribute("aria-label", "Move " + row.name + " down");
      down.disabled = row.index === rows.length - 1;

      if (focusRowIndex !== null && row.index === focusRowIndex) focusedSelect = select;
      const mergedExtra = Array.isArray(row.mergedLaneKeys) && row.mergedLaneKeys.length > 1
        ? row.mergedLaneKeys.length - 1
        : 0;
      const extraChildren = [];
      if (mergedExtra > 0) {
        const mergedBadge = env.document.createElement("span");
        mergedBadge.className = "drum-setup-merged-badge";
        mergedBadge.textContent = `+${mergedExtra} merged`;
        mergedBadge.title = row.mergedLaneKeys.join("\n");
        mergedBadge.style.fontSize = "11px";
        mergedBadge.style.opacity = "0.75";
        mergedBadge.style.whiteSpace = "nowrap";
        extraChildren.push(mergedBadge);
      }
      line.append(label, select, up, down, midiInput, midiBadge, ...extraChildren);
      list.append(line);
    }

    // 4. Auto-detect and Hide unassigned rows.
    const drumSwitch = (text, checked, kind) => {
      const box = env.document.createElement("input");
      box.type = "checkbox";
      box.checked = Boolean(checked);
      box.addEventListener("change", () => drumAction({ kind, on: box.checked }));
      return labeled(text, box);
    };
    const options = env.document.createElement("div");
    options.className = "row drum-setup-options";
    options.style.display = "flex";
    options.style.alignItems = "center";
    options.style.flexWrap = "wrap";
    options.style.gap = "12px";
    options.style.marginTop = "10px";
    const detectNow = makeButton("Auto-detect now", () => drumAction({ kind: "auto_detect" }));
    detectNow.title = "Match the drum rows to this mapset's samples by their sound";
    options.append(
      drumSwitch("Auto-detect on open", drumView.autoDetect, "set_auto_detect"),
      drumSwitch("Hide unassigned rows", drumView.hideUnassigned, "set_hide_unassigned"),
      detectNow,
    );

    // 5. VST3 drum instrument toggle & selector (`dawsu.drumVst3` in localStorage).
    const storage = env.window?.localStorage ?? globalThis.localStorage;
    let drumVst3 = readDrumVst3(storage);
    let vst3Plugins = [];

    const vst3Toggle = env.document.createElement("input");
    vst3Toggle.type = "checkbox";
    vst3Toggle.checked = drumVst3.enabled;
    const vst3Select = env.document.createElement("select");
    vst3Select.setAttribute("aria-label", "VST3 drum instrument");
    vst3Select.style.flex = "1 1 auto";
    vst3Select.style.minWidth = "180px";
    const vst3Status = env.document.createElement("div");
    vst3Status.style.fontSize = "11px";
    vst3Status.style.color = "var(--editor-secondary)";
    vst3Status.style.marginTop = "4px";

    const fillVst3Select = () => {
      vst3Select.innerHTML = "";
      vst3Select.append(new OptionCtor(vst3Plugins.length ? "Select VST3 drum instrument…" : drumVst3.enabled ? "No VST3 instruments scanned" : "Off: the lanes' samples play", ""));
      for (const choice of vst3Plugins) {
        vst3Select.append(new OptionCtor(choice.name + (choice.vendor ? " · " + choice.vendor : ""), choice.id));
      }
      if (drumVst3.pluginId && vst3Plugins.some(c => c.id === drumVst3.pluginId)) {
        vst3Select.value = drumVst3.pluginId;
      } else if (drumVst3.pluginId && drumVst3.pluginName) {
        vst3Select.append(new OptionCtor(drumVst3.pluginName, drumVst3.pluginId));
        vst3Select.value = drumVst3.pluginId;
      } else {
        vst3Select.value = "";
      }
      vst3Select.disabled = !drumVst3.enabled;
    };

    const syncVst3 = async () => {
      if (!drumVst3.enabled) return;
      const picked = vst3Plugins.find(c => c.id === drumVst3.pluginId) ?? (drumVst3.pluginName ? {
        id: drumVst3.pluginId,
        name: drumVst3.pluginName,
        path: drumVst3.pluginPath,
      } : null);
      const hits = sceneDrumHitsToNotes(state.scene, state.view.drumView ?? drumView);
      try {
        const result = await syncDrumVst3Track(invoke, { plugin: picked, hits });
        vst3Status.textContent = result
          ? `Drum Map (VST3) track ready${picked?.name ? " · " + picked.name : ""} (${result.addedNotes} mapped ${result.addedNotes === 1 ? "hit" : "hits"}).`
          : "";
      } catch (err) {
        vst3Status.textContent = String(err);
      }
    };

    const scanVst3 = async (andSync = false) => {
      vst3Status.textContent = "Reading VST3 instruments…";
      try {
        // Instruments only, each with its class id (the file listing had effects too and no ids):
        // the last scan's list, else a scan, which launches every plug-in the first time.
        let plugins = (await invoke("keysounds_action", { payload: { kind: "view" } }).catch(() => null))?.vst3Plugins ?? [];
        if (!plugins.length) {
          vst3Status.textContent = "Scanning VST3 plug-ins… the first scan takes a few minutes";
          plugins = (await invoke("vst3_scan"))?.plugins ?? [];
        }
        vst3Plugins = vst3InstrumentOptions(plugins);
        if (drumVst3.enabled && !drumVst3.pluginId && vst3Plugins.length) {
          drumVst3 = writeDrumVst3(storage, {
            enabled: true,
            pluginId: vst3Plugins[0].id,
            pluginName: vst3Plugins[0].name,
            pluginPath: vst3Plugins[0].path,
          });
        }
        fillVst3Select();
        vst3Status.textContent = vst3Plugins.length
          ? `Found ${vst3Plugins.length} VST3 ${vst3Plugins.length === 1 ? "instrument" : "instruments"}.`
          : "No VST3 instruments found in the system VST3 folder.";
        if (andSync && drumVst3.enabled) await syncVst3();
      } catch (err) {
        vst3Status.textContent = String(err);
      }
    };

    const scanBtn = makeButton("Refresh VST3", () => { ctx.run(() => scanVst3(drumVst3.enabled)); });
    vst3Toggle.addEventListener("change", () => {
      drumVst3 = writeDrumVst3(storage, { ...drumVst3, enabled: vst3Toggle.checked });
      syncDrumVst3Button();
      vst3Select.disabled = !drumVst3.enabled;
      if (drumVst3.enabled) {
        ctx.run(() => (vst3Plugins.length ? syncVst3() : scanVst3(true)));
      } else {
        vst3Status.textContent = "Using mapset sample lanes.";
      }
    });
    vst3Select.addEventListener("change", () => {
      const picked = vst3Plugins.find(c => c.id === vst3Select.value) ?? null;
      drumVst3 = writeDrumVst3(storage, {
        enabled: vst3Toggle.checked,
        pluginId: picked?.id ?? "",
        pluginName: picked?.name ?? "",
        pluginPath: picked?.path ?? "",
      });
      if (drumVst3.enabled) ctx.run(() => syncVst3());
    });
    fillVst3Select();

    const vst3Row = env.document.createElement("div");
    vst3Row.className = "row drum-vst3-row";
    vst3Row.style.display = "flex";
    vst3Row.style.alignItems = "center";
    vst3Row.style.flexWrap = "wrap";
    vst3Row.style.gap = "8px";
    vst3Row.style.marginTop = "10px";
    vst3Row.append(labeled("Use VST3 sounds for drum map", vst3Toggle), vst3Select, scanBtn);

    const vst3Wrap = env.document.createElement("div");
    vst3Wrap.append(vst3Row, vst3Status);

    ctx.modal(
      "drum-map-setup",
      "Drum Map Setup",
      [labeled("Preset", presetBar), list, options, vst3Wrap],
      [["Done", () => ctx.closeModal(), true]],
    );
    if (drumVst3.enabled) ctx.run(() => scanVst3(false));
    // An instrument loaded from the VST3 bar already plays the kit live: say so here.
    invoke("drum_vst_action", { payload: { kind: "status" } }).then(live => {
      if (live?.loaded && live.enabled && !drumVst3.enabled) vst3Status.textContent = `${live.pluginName} plays the kit live (VST3 in the lane bar).`;
    }).catch(() => {});
    focusedSelect?.focus?.();
  }

  function deletableLane() {
    if (!state.scene || state.view.busy || state.drag || !state.lanePositions.has(state.view.activeLane)) return null;
    const lane = state.scene.lanes?.[state.view.activeLane];
    return lane?.canDelete ? lane : null;
  }

  // The Add lane row at the end of the lane column (LaneHeaders part) and the menus' Add lane….
  function openAddLane() {
    if (!state.scene || state.view.busy || state.drag) return;
    const map = state.scene.path;
    ctx.run(async () => {
      if (state.scene?.path !== map || state.view.busy || state.drag) return;
      const candidates = await invoke("lane_add_candidates", { map });
      if (state.scene?.path !== map || state.view.busy || state.drag) return;
      if (!candidates.length) {
        ctx.modal("add-lane", "Add lane", [paragraph("No new samples or hidden lanes. Put a WAV, OGG, or MP3 file in the map folder to add a lane.")],
          [["Done", () => ctx.closeModal(), true]]);
        return;
      }
      const OptionCtor = env.Option ?? Option;
      const lane = env.document.createElement("select");
      lane.append(...candidates.map(candidate => new OptionCtor(candidate.name, candidate.key)));
      lane.value = candidates[0].key;
      ctx.modal("add-lane", "Add lane", [labeled("Sample", lane)], [
        ["Cancel", () => ctx.closeModal()],
        ["Add", () => {
          const target = { map, lane: lane.value };
          ctx.closeModal();
          ctx.act({ kind: "show_lane", target });
        }, true],
      ]);
    });
  }

  // Edit › Delete active lane… and the lane menu's Delete lane… (menus.js); v3 has no toolbar button.
  function deleteActiveLane() {
    const lane = deletableLane();
    if (!lane) return;
    const target = { map: state.scene.path, lane: lane.sourceKey };
    const revision = state.scene.laneRevision;
    const remove = () => ctx.act({ kind: "delete_lane", target, revision });
    if (!lane.hitCount) {
      remove();
      return;
    }
    ctx.modal("delete-lane", "Delete lane", [
      paragraph("Delete " + lane.name + " and its " + lane.hitCount + (lane.hitCount === 1 ? " hit?" : " hits?")),
      paragraph("Undo restores the lane and its hits. The sample file stays in the map folder."),
    ], [
      ["Cancel", () => ctx.closeModal(), true],
      ["Delete", () => { ctx.closeModal(); remove(); }],
    ]);
  }

  function laneTint(lane, active = false) {
    if (!lane) return null;
    // Picked colour or none: an uncoloured lane's row stays grey (Yoge, ADR 0068). v3: 8 %, 16 % when active.
    const colour = state.laneColours.get(lane.colourKey);
    return colour ? colour + (active ? "29" : "14") : null;
  }

  function setLaneHeight(height) {
    if (state.scene && !state.view.busy && !state.drag) ctx.changeView(state.scene.viewStart, state.scene.zoom, height);
  }

  function openDrumVstModal() {
    if (!state.scene || state.view.busy) return;
    const OptionCtor = env.Option ?? env.window?.Option ?? Option;
    let vst3Plugins = [];
    let live = state.view.drumVst ?? { loaded: false, enabled: false, mappedLanes: 0 };

    const statusLine = paragraph("");
    statusLine.style.fontSize = "12px";
    statusLine.style.color = "var(--editor-secondary)";

    const enableBox = env.document.createElement("input");
    enableBox.type = "checkbox";
    enableBox.checked = Boolean(live.loaded && live.enabled);
    enableBox.disabled = !live.loaded;

    const pluginSelect = env.document.createElement("select");
    pluginSelect.setAttribute("aria-label", "VST3 drum instrument");
    pluginSelect.style.flex = "1 1 auto";
    pluginSelect.style.minWidth = "220px";

    const exactBox = env.document.createElement("input");
    exactBox.type = "checkbox";
    exactBox.checked = false; // Tiered velocity is default.

    const renderInfo = paragraph("");
    renderInfo.style.fontSize = "12px";
    renderInfo.style.color = "var(--editor-secondary)";

    const openEditorBtn = makeButton("Open instrument", () => {
      ctx.run(async () => {
        await invoke("drum_vst_action", { payload: { kind: "open_editor" } });
      });
    });
    const saveStateBtn = makeButton("Save state…", () => {
      ctx.run(async () => {
        const res = await invoke("drum_vst_action", { payload: { kind: "save_state" } });
        if (res?.saved) statusLine.textContent = "Saved state to " + res.path;
      });
    });
    const loadStateBtn = makeButton("Load state…", () => {
      ctx.run(async () => {
        const res = await invoke("drum_vst_action", { payload: { kind: "load_state" } });
        if (res?.loaded) statusLine.textContent = "Loaded state from " + res.path;
      });
    });
    const syncStateBtn = makeButton("Save to session", () => {
      ctx.run(async () => {
        await invoke("drum_vst_action", { payload: { kind: "sync_state" } });
        statusLine.textContent = "Instrument preset saved to this map's session.";
      });
    });
    const unloadBtn = makeButton("Unload", () => {
      ctx.run(async () => {
        live = await invoke("drum_vst_action", { payload: { kind: "unload" } });
        await ctx.update(null, true);
        refreshControls();
      });
    });
    const renderBtn = makeButton("Render drums to WAVs…", () => {
      ctx.run(async () => {
        renderBtn.disabled = true;
        renderInfo.textContent = "Rendering WAVs via offline VST3 host…";
        try {
          const res = await invoke("drum_vst_action", { payload: { kind: "render_wavs", exact: exactBox.checked } });
          await ctx.update(null, false);
          renderInfo.textContent = `Staged ${res.renderedCount} WAV ${res.renderedCount === 1 ? "file" : "files"} and switched ${res.hitCount} mapped ${res.hitCount === 1 ? "hit" : "hits"} onto lanes (written to the mapset when you Save).`;
        } catch (err) {
          renderInfo.textContent = String(err);
        } finally {
          renderBtn.disabled = !live.loaded;
        }
      });
    });

    const refreshPlan = async () => {
      if (!live.loaded) {
        renderInfo.textContent = "Load a VST3 drum instrument to render WAVs.";
        return;
      }
      try {
        const plan = await invoke("drum_vst_action", { payload: { kind: "plan_render", exact: exactBox.checked } });
        const modeLabel = exactBox.checked ? "exact per-volume" : "tiered velocity";
        renderInfo.textContent = `${plan.hitCount} mapped ${plan.hitCount === 1 ? "hit" : "hits"} → ${plan.jobCount} WAV ${plan.jobCount === 1 ? "file" : "files"} (${modeLabel}).`;
      } catch (err) {
        renderInfo.textContent = String(err);
      }
    };

    const refreshControls = () => {
      const loaded = Boolean(live?.loaded);
      const enabled = Boolean(loaded && live.enabled);
      enableBox.checked = enabled;
      enableBox.disabled = !loaded;
      openEditorBtn.disabled = !loaded;
      saveStateBtn.disabled = !loaded;
      loadStateBtn.disabled = !loaded;
      syncStateBtn.disabled = !loaded;
      unloadBtn.disabled = !loaded;
      renderBtn.disabled = !loaded;
      statusLine.textContent = !loaded
        ? "No VST3 drum instrument loaded."
        : enabled
          ? `Live · ${live.mappedLanes ?? 0} mapped lanes · ${live.pluginName || "VST3"}`
          : `Sample playback (loaded: ${live.pluginName || "VST3"})`;
      syncDrumVst3Button();
      ctx.run(() => refreshPlan());
    };

    const fillSelect = () => {
      pluginSelect.innerHTML = "";
      pluginSelect.append(new OptionCtor(vst3Plugins.length ? "Choose VST3 drum instrument…" : "No .vst3 plug-ins found in VST3 folder", ""));
      for (const p of vst3Plugins) {
        pluginSelect.append(new OptionCtor(p.name + (p.vendor ? " · " + p.vendor : ""), p.path + "||" + (p.id || "")));
      }
      if (live?.pluginPath) {
        const match = vst3Plugins.find(p => p.path === live.pluginPath);
        if (match) {
          pluginSelect.value = match.path + "||" + (match.id || "");
        } else {
          const customLabel = live.pluginName || live.pluginPath;
          const customVal = live.pluginPath + "||" + (live.pluginUid || "");
          pluginSelect.append(new OptionCtor(customLabel, customVal));
          pluginSelect.value = customVal;
        }
      }
    };

    const loadInstalled = async () => {
      try {
        const res = await invoke("drum_vst_action", { payload: { kind: "list_installed" } });
        vst3Plugins = (res?.plugins ?? []).map(p => ({
          id: "",
          name: p.name || p.path,
          vendor: "",
          path: p.path || "",
        })).filter(p => p.path);
        fillSelect();
        if (!live?.loaded) {
          statusLine.textContent = vst3Plugins.length
            ? `Found ${vst3Plugins.length} installed VST3 ${vst3Plugins.length === 1 ? "plug-in" : "plug-ins"} in your VST3 folder.`
            : "No VST3 plug-ins found in the system VST3 folder. Use Browse… to pick one.";
        }
      } catch (err) {
        statusLine.textContent = String(err);
      }
    };

    const loadSelectedPath = async (pluginPath, pluginUid = null) => {
      if (!pluginPath) return;
      loadBtn.disabled = true;
      browseBtn.disabled = true;
      statusLine.textContent = "Loading VST3 instrument…";
      try {
        live = await invoke("drum_vst_action", { payload: { kind: "load", pluginPath, pluginUid: pluginUid || null } });
        await ctx.update(null, true);
        fillSelect();
        refreshControls();
      } catch (err) {
        statusLine.textContent = String(err);
      } finally {
        loadBtn.disabled = false;
        browseBtn.disabled = false;
      }
    };

    const loadBtn = makeButton("Load", () => {
      const val = pluginSelect.value;
      if (!val) return;
      const [pluginPath, pluginUid] = val.split("||");
      ctx.run(() => loadSelectedPath(pluginPath, pluginUid || null));
    });

    const browseBtn = makeButton("Browse…", () => {
      ctx.run(async () => {
        const res = await invoke("drum_vst_action", { payload: { kind: "browse" } });
        if (!res?.picked || !res?.path) return;
        if (!vst3Plugins.some(p => p.path === res.path)) {
          vst3Plugins = [...vst3Plugins, { id: "", name: res.name || res.path, vendor: "", path: res.path }];
          fillSelect();
        }
        pluginSelect.value = res.path + "||";
        await loadSelectedPath(res.path, null);
      });
    });

    const refreshBtn = makeButton("Refresh", () => {
      ctx.run(() => loadInstalled());
    });

    enableBox.addEventListener("change", () => {
      ctx.run(async () => {
        live = await invoke("drum_vst_action", { payload: { kind: "toggle", enabled: enableBox.checked } });
        await ctx.update(null, true);
        refreshControls();
      });
    });
    exactBox.addEventListener("change", () => ctx.run(() => refreshPlan()));

    const pickerRow = env.document.createElement("div");
    pickerRow.className = "row";
    pickerRow.style.display = "flex";
    pickerRow.style.gap = "8px";
    pickerRow.style.flexWrap = "wrap";
    pickerRow.append(pluginSelect, loadBtn, browseBtn, refreshBtn);

    const actionsRow = env.document.createElement("div");
    actionsRow.className = "row";
    actionsRow.style.display = "flex";
    actionsRow.style.gap = "8px";
    actionsRow.style.flexWrap = "wrap";
    actionsRow.style.marginTop = "8px";
    actionsRow.append(openEditorBtn, saveStateBtn, loadStateBtn, syncStateBtn, unloadBtn);

    const renderRow = env.document.createElement("div");
    renderRow.className = "row";
    renderRow.style.display = "flex";
    renderRow.style.gap = "10px";
    renderRow.style.alignItems = "center";
    renderRow.style.flexWrap = "wrap";
    renderRow.style.marginTop = "12px";
    renderRow.append(labeled("Exact per-volume WAVs (off = Tiered)", exactBox), renderBtn);

    fillSelect();
    refreshControls();

    ctx.modal("drum-vst", "Drum instrument (VST3)", [
      statusLine,
      labeled("Use the instrument for mapped drum lanes", enableBox),
      pickerRow,
      actionsRow,
      renderRow,
      renderInfo,
    ], [["Done", () => ctx.closeModal(), true]]);
    ctx.run(() => loadInstalled());
  }

  function syncDrumVst3Button() {
    // The piano slot names the instrument playing the kit and opens the list; the Edit instrument
    // icon beside it opens the loaded VST3's own window (as in Cubase).
    const btn = $("drums-vst3-toggle");
    const editBtn = $("drums-vst3-edit");
    if (!btn) return;
    const live = state.view.drumVst;
    const inDrums = !!state.view.drumView?.enabled;
    const visible = inDrums || !!live?.loaded;
    btn.hidden = !visible;
    const active = Boolean(live?.loaded && live.enabled);
    btn.ariaPressed = String(active);
    const name = active ? live.pluginName : "Samples";
    const label = $("drums-vst3-name");
    if (label) label.textContent = name;
    btn.title = active
      ? `Drum instrument: ${live.pluginName} plays ${live.mappedLanes ?? 0} lanes. Click to choose another`
      : "Drum instrument: the lanes' samples play. Click to choose a VST3 instrument";
    if (editBtn) {
      editBtn.hidden = !visible;
      editBtn.disabled = !live?.loaded;
      editBtn.title = live?.loaded ? `Open ${live.pluginName}'s window` : "Load a VST3 instrument first";
    }
  }

  function bindLanes() {
    registerModal("openDrumVstModal", openDrumVstModal);
    $("samples-view").addEventListener("click", () => {
      if (state.scene && !state.view.busy && !state.drag && state.view.drumView?.enabled) {
        setDrumView(false);
      }
      ctx.ui()?.setMode?.("hitsounds");
    });
    $("drums-view").addEventListener("click", () => {
      if (!state.scene || state.view.busy || state.drag) return;
      ctx.ui()?.setMode?.("drums");
      if (state.view.drumView?.enabled) openDrumMapSetup();
      else setDrumView(true);
    });
    const keysoundsBtn = $("keysounds-view");
    if (keysoundsBtn) {
      keysoundsBtn.addEventListener("click", () => {
        if (!state.scene || state.view.busy || state.drag) return;
        const arrange = $("editor-arrange");
        const active = Boolean(arrange?.classList?.contains?.("keysounds-active")) || keysoundsBtn.getAttribute?.("aria-pressed") === "true";
        if (active) {
          ctx.ui()?.setMode?.(state.view.drumView?.enabled ? "drums" : "hitsounds");
        } else {
          ctx.ui()?.setMode?.("keysounds");
          openModal("openKeysounds");
        }
      });
    }
    const vst3Btn = $("drums-vst3-toggle");
    if (vst3Btn) {
      vst3Btn.addEventListener("click", () => {
        if (!state.scene || state.view.busy || state.drag) return;
        if (modals.openDrumStudio ?? globalThis.openDrumStudio) openModal("openDrumStudio");
        else openDrumVstModal();
      });
    }
    const editBtn = $("drums-vst3-edit");
    if (editBtn) {
      editBtn.addEventListener("click", () => {
        if (!state.scene || !state.view.drumVst?.loaded) return;
        ctx.run(() => invoke("drum_vst_action", { payload: { kind: "open_editor" } }));
      });
    }
  }

  Object.assign(ctx, {
    hydrateLaneLayout, saveLaneLayout, reorderSampleFolder, folderHeaderModel,
    laneDisplayName, laneSound, laneTitle, savedLaneRows, orderedLaneRows,
    familyMains, familyOrder, adjacentLaneForMove, moveLane, renameLane,
    refreshLanePresentation, groupedLaneRows, renderLanes, currentMixer,
    mixerModel, currentLaneHeaders, laneHeaderModel, laneHeaderAction,
    mixSelectedLanes, volumeScopeHint, updateVolumeScope, selectVolumeLane,
    requestDrumMap, setDrumView, drumMapAction, openDrumMapSetup, openDrumVstModal, syncDrumVst3Button, deletableLane, openAddLane, deleteActiveLane,
    laneTint, setLaneHeight, bindLanes,
  });
}
