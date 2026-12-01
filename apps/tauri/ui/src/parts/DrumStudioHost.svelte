<script>
  import { onMount } from "svelte";
  import { bridge } from "../lib/bridge.svelte.js";
  import { invoke } from "../lib/ipc.js";
  import DrumInstrumentBar from "./DrumInstrumentBar.svelte";
  import DrumMapEditorModal from "./DrumMapEditorModal.svelte";
  import Vst3BounceModal from "./Vst3BounceModal.svelte";

  let barOpen = $state(false);
  let mapEditorOpen = $state(false);
  let bounceOpen = $state(false);
  let busy = $state(false);
  let plugins = $state([]);
  let scanning = $state(false);
  let sidecarAvailable = $state(true);
  let bounceSamples = $state([]);
  let baseBytes = $state(0);
  let bouncedBytes = $state(0);
  let bounceFormat = $state("ogg_vorbis");
  let bounceMode = $state("tiered");
  let bounceAutoTrim = $state(true);
  let bounceNormalize = $state(true);

  const drumView = $derived(bridge.view?.drumView ?? null);
  const drumVst = $derived(bridge.view?.drumVst ?? null);
  const loadedId = $derived(drumVst?.loaded ? (drumVst.pluginUid || drumVst.pluginPath || "vst3") : null);
  const activeInstrumentId = $derived(loadedId && drumVst.enabled ? loadedId : "builtin:stock");
  const presets = $derived((drumView?.presets ?? []).map(name => ({ id: name, name })));
  const rows = $derived(drumView?.rows ?? []);

  // Pause timeline shortcuts while a Drum Studio modal is open.
  $effect(() => {
    const modalOpen = mapEditorOpen || bounceOpen;
    bridge.setModalOpen("drum-studio", modalOpen);
    return () => bridge.setModalOpen("drum-studio", false);
  });

  function reportError(title, err) {
    bridge.showToast({ tone: "error", title, body: String(err) });
  }

  // Shows the plug-ins the last scan found at once; a scan launches every plug-in to learn which
  // are instruments, which takes minutes, so it runs only with nothing cached or when asked.
  async function scanPlugins({ force = false } = {}) {
    if (scanning) return;
    if (!force) {
      const cached = await invoke("keysounds_action", { payload: { kind: "view" } }).catch(() => null);
      if (cached?.vst3Plugins?.length) {
        plugins = cached.vst3Plugins;
        sidecarAvailable = cached.sidecarAvailable !== false;
        return;
      }
    }
    scanning = true;
    try {
      const report = await invoke("vst3_scan");
      plugins = report?.plugins ?? [];
      sidecarAvailable = report?.sidecar_available !== false;
    } catch (err) {
      plugins = [];
      reportError("Scan VST3", err);
    } finally {
      scanning = false;
    }
  }

  async function selectInstrument(choice) {
    if (!choice) return;
    // The samples, or the VST3 already loaded: only the live switch changes, nothing reloads.
    const isBuiltin = Boolean(choice.builtin || choice.kind === "builtin");
    const sameVst = !isBuiltin && loadedId && (choice.uid ?? choice.id) === loadedId;
    if (isBuiltin || sameVst) {
      try {
        if (drumVst?.loaded) await invoke("drum_vst_action", { payload: { kind: "toggle", enabled: Boolean(sameVst) } });
        bridge.callAction("act", null, true);
        barOpen = false;
      } catch (err) {
        reportError("Drum Instrument", err);
      }
      return;
    }
    if (!choice.path) return;
    busy = true;
    try {
      await invoke("drum_vst_action", {
        payload: { kind: "load", pluginPath: choice.path, pluginUid: choice.uid ?? null },
      });
      const built = await invoke("drum_vst_action", {
        payload: { kind: "build_kit_map", pluginName: choice.name ?? "" },
      }).catch(() => null);
      if (built?.ok) {
        bridge.showToast({
          tone: "success",
          title: `Built ${built.kitName} drum map`,
          body: `${built.rowCount} kit pieces mapped to MIDI.`,
        });
      }
      bridge.callAction("act", null, true);
      barOpen = false;
    } catch (err) {
      reportError("Load Drum VST3", err);
    } finally {
      busy = false;
    }
  }

  async function rebuildFromInstrument() {
    if (!drumVst?.loaded || busy) return;
    busy = true;
    try {
      const built = await invoke("drum_vst_action", {
        payload: {
          kind: "build_kit_map",
          pluginName: drumVst.pluginName ?? "",
          refreshNotes: true,
          createVirtualLanes: true,
        },
      });
      if (built?.ok) {
        bridge.showToast({
          tone: "success",
          title: `Rebuilt ${built.kitName} drum map`,
          body: `${built.rowCount} kit pieces mapped to MIDI.`,
        });
      }
      bridge.callAction("act", null, true);
    } catch (err) {
      reportError("Rebuild Drum Map", err);
    } finally {
      busy = false;
    }
  }

  async function selectPreset(name) {
    const map = bridge.scene?.path;
    if (!map || !name) return;
    try {
      await invoke("drum_map_action", { map, action: { kind: "load_builtin", name } });
      bridge.callAction("act", null, true);
    } catch (err) {
      reportError("Drum Map Preset", err);
    }
  }


  async function testRow(index) {
    const note = rows[index]?.midiNote ?? 36;
    await invoke("drum_vst_action", { payload: { kind: "preview_note", note, velocity: 110 } }).catch(() => {});
  }

  async function setChoke(index, group) {
    try {
      await invoke("drum_vst_action", {
        payload: { kind: "set_choke_group", rowIndex: index, chokeGroup: group },
      });
      bridge.callAction("act", null, true);
    } catch (err) {
      reportError("Choke Group", err);
    }
  }

  async function importDrumMap() {
    try {
      const res = await invoke("drum_vst_action", { payload: { kind: "import_dawsudrum" } });
      if (res?.imported) bridge.callAction("act", null, true);
    } catch (err) {
      reportError("Import Drum Map", err);
    }
  }

  async function exportDrumMap() {
    try {
      const res = await invoke("drum_vst_action", { payload: { kind: "export_dawsudrum" } });
      if (res?.exported) {
        bridge.showToast({ tone: "success", title: "Saved drum map", body: res.path });
      }
    } catch (err) {
      reportError("Save Drum Map", err);
    }
  }

  let bounceReqSeq = 0;

  async function previewBounce({ mode, format, autoTrim, normalize } = {}) {
    const seq = ++bounceReqSeq;
    busy = true;
    try {
      const res = await invoke("drum_vst_action", {
        payload: {
          kind: "preview_render",
          exact: (mode ?? bounceMode) === "exact",
          format: format ?? bounceFormat,
          autoTrim: autoTrim ?? bounceAutoTrim,
          normalize: normalize ?? bounceNormalize,
        },
      });
      if (seq !== bounceReqSeq) return;
      bounceSamples = res?.samples ?? [];
      const realBase = Number(res?.baseBytes) || 0;
      const realBounced = Number(res?.bouncedBytes) || 0;
      const budget = await invoke("bounce_osz_budget", { baseBytes: realBase, bouncedBytes: realBounced }).catch(() => null);
      if (seq !== bounceReqSeq) return;
      baseBytes = budget?.baseBytes ?? realBase;
      bouncedBytes = budget?.bouncedBytes ?? realBounced;
    } catch (err) {
      if (seq !== bounceReqSeq) return;
      bounceSamples = [];
      if (!String(err).toLowerCase().includes("cancelled")) {
        reportError("Bounce Preview", err);
      }
    } finally {
      if (seq === bounceReqSeq) busy = false;
    }
  }

  async function cancelBounce() {
    bounceReqSeq += 1;
    await invoke("drum_vst_action", { payload: { kind: "cancel_bounce" } }).catch(() => {});
    busy = false;
  }

  async function commitBounce() {
    const seq = ++bounceReqSeq;
    busy = true;
    try {
      const res = await invoke("drum_vst_action", {
        payload: {
          kind: "render_wavs",
          exact: bounceMode === "exact",
          format: bounceFormat,
          normalize: bounceNormalize,
          autoTrim: bounceAutoTrim,
        },
      });
      if (seq !== bounceReqSeq) return;
      bounceOpen = false;
      bridge.showToast({
        tone: "success",
        title: "Bounced VST3 drums",
        body: `Staged ${res?.renderedCount ?? 0} samples across ${res?.hitCount ?? 0} hits.`,
      });
      bridge.callAction("act", null, true);
    } catch (err) {
      if (seq !== bounceReqSeq) return;
      if (!String(err).toLowerCase().includes("cancelled")) {
        reportError("Bounce VST3 Kit", err);
      }
    } finally {
      if (seq === bounceReqSeq) busy = false;
    }
  }

  function openStudio(opts = null) {
    if (!bridge.scene) return;
    // The toolbar's piano slot toggles the list; `{ force: true }` opens it idempotently (e.g. Vst3Kit starter).
    barOpen = opts?.force ? true : !barOpen;
    if (!barOpen) return;
    if (!plugins.length) scanPlugins();
  }

  function openMapEditor() {
    if (!bridge.scene) return;
    mapEditorOpen = true;
  }

  function openBounce() {
    if (!bridge.scene) return;
    bounceOpen = true;
    previewBounce({ mode: bounceMode, format: bounceFormat });
  }

  onMount(() => {
    const disposers = [
      bridge.registerModal("openDrumStudio", openStudio),
      bridge.registerModal("openDrumMapEditor", openMapEditor),
      bridge.registerModal("openVst3Bounce", openBounce),
    ];
    return () => disposers.forEach(dispose => dispose());
  });
</script>

{#if bridge.scene && barOpen}
  <DrumInstrumentBar
    open={barOpen}
    anchor={document.getElementById("drums-vst3-toggle")}
    {plugins}
    {activeInstrumentId}
    {sidecarAvailable}
    {scanning}
    loading={busy}
    onselect={selectInstrument}
    onscan={() => scanPlugins({ force: true })}
    onopenmap={openMapEditor}
    onrebuild={drumVst?.loaded ? rebuildFromInstrument : null}
    onadvanced={() => bridge.openModal("openDrumVstModal")}
    onopenbounce={openBounce}
    onclose={() => { barOpen = false; }}
  />
{/if}

<DrumMapEditorModal
  open={mapEditorOpen}
  {presets}
  activePreset={drumView?.name ?? ""}
  {rows}
  onselectpreset={selectPreset}
  ontest={testRow}
  onsetchoke={setChoke}
  onimport={importDrumMap}
  onexport={exportDrumMap}
  onrebuild={rebuildFromInstrument}
  canRebuild={Boolean(drumVst?.loaded)}
  onclose={() => { mapEditorOpen = false; }}
/>

<Vst3BounceModal
  open={bounceOpen}
  {busy}
  {baseBytes}
  {bouncedBytes}
  samples={bounceSamples}
  bind:format={bounceFormat}
  bind:mode={bounceMode}
  bind:autoTrim={bounceAutoTrim}
  bind:normalize={bounceNormalize}
  onrender={previewBounce}
  oncancel={cancelBounce}
  onaudition={sample => invoke("drum_vst_action", { payload: { kind: "preview_note", note: sample.pitch ?? 36, velocity: sample.velocity ?? 100 } }).catch(() => {})}
  oncommit={commitBounce}
  onclose={() => { bounceOpen = false; }}
/>
