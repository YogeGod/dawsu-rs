<script>
  import { autoMatchDrumPreset, formatHostLatency, groupDrumInstruments } from "../lib/drumVst3.js";
  import InstrumentMenu from "./InstrumentMenu.svelte";

  // The drum kit's instrument list, under the toolbar's piano slot (#drums-vst3-toggle): the
  // built-in kits and every scanned VST3 instrument, then Scan, the drum map, settings and Bounce.
  // The plug-in's own window opens from the Edit instrument icon beside the slot, as in Cubase.
  let {
    open = false,
    anchor = null,
    plugins = [],
    activeInstrumentId = "builtin:stock",
    sidecarAvailable = true,
    scanning = false,
    loading = false,
    blockFrames = 512,
    sampleRate = 48000,
    onselect = null,
    onscan = null,
    onopenmap = null,
    onrebuild = null,
    onopenbounce = null,
    onadvanced = null,
    onclose = null,
  } = $props();

  const grouped = $derived(groupDrumInstruments(plugins));
  const latencyText = $derived(formatHostLatency(blockFrames, sampleRate));
  const status = $derived(scanning ? "Scanning VST3 plug-ins… the first scan takes a few minutes"
    : loading ? "Loading the instrument…" : sidecarAvailable ? `Host ready · ${latencyText}` : "Built-in mode");
  const item = choice => ({ key: choice.id, name: choice.name, detail: choice.vendor || "VST3", active: activeInstrumentId === choice.id, disabled: loading, choice });
  const groups = $derived([
    { title: "Built-in", items: grouped.builtin.map(item) },
    { title: "VST3 instruments", items: grouped.vst3.map(item), empty: scanning ? "Scanning…" : "None found: Scan VST3" },
  ]);
  const actions = $derived([
    { key: "scan", label: scanning ? "Scanning…" : "Scan VST3", disabled: scanning },
    { key: "map", label: "Drum Map…" },
    ...(onrebuild ? [{ key: "rebuild", label: "Rebuild Kit Map from Instrument", disabled: loading }] : []),
    ...(onadvanced ? [{ key: "advanced", label: "VST3 Settings & State…" }] : []),
    { key: "bounce", label: "Bounce VST3 Kit…" },
  ]);
  const run = { scan: () => onscan?.(), map: () => onopenmap?.(), rebuild: () => onrebuild?.(), advanced: () => onadvanced?.(), bounce: () => onopenbounce?.() };
</script>

<InstrumentMenu {open} {anchor} label="Drum instruments" {status} {groups} {actions}
  onpick={picked => onselect?.({ ...picked.choice, preset: autoMatchDrumPreset(picked.choice.name) })}
  onaction={key => { if (key !== "scan") onclose?.(); run[key]?.(); }}
  {onclose} />
