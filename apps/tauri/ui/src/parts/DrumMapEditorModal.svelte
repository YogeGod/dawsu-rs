<script>
  import { onDestroy } from "svelte";
  import { CHOKE_GROUP_OPTIONS, formatChokeGroup, formatMidiNoteLabel, groupDrumPresets } from "../lib/drumMapEditor.js";

  let {
    open = false,
    presets = [],
    activePreset = "",
    rows = [],
    onselectpreset = null,
    ontest = null,
    onmidilearn = null,
    oncancellearn = null,
    onsetchoke = null,
    onimport = null,
    onexport = null,
    onrebuild = null,
    canRebuild = false,
    onclose = null,
  } = $props();

  let learningRow = $state(null);
  const grouped = $derived(groupDrumPresets(presets));
  const activeIsPreset = $derived(presets.some(preset => (preset.id ?? preset.name) === activePreset));

  function cancelLearn() {
    if (learningRow !== null) {
      learningRow = null;
      oncancellearn?.();
    }
  }

  function startLearn(index) {
    if (learningRow === index) {
      cancelLearn();
      return;
    }
    learningRow = index;
    onmidilearn?.(index);
  }

  function closeModal() {
    cancelLearn();
    onclose?.();
  }

  function onKeydown(event) {
    if (event.key === "Escape" && open) {
      if (learningRow !== null) cancelLearn();
      else closeModal();
    }
  }

  onDestroy(() => cancelLearn());
</script>

<svelte:window onkeydown={onKeydown} />

{#if open}
  <div class="dme-backdrop" role="dialog" aria-modal="true" aria-label="Drum Map Editor">
    <div class="dme-modal">
      <header class="dme-head">
        <h2>Drum Map Editor</h2>
        <select aria-label="Drum map preset" onchange={e => onselectpreset?.(e.currentTarget.value)}>
          {#if activePreset && !activeIsPreset}
            <option value={activePreset} selected disabled>{activePreset}</option>
          {/if}
          {#if grouped.free.length}
            <optgroup label="Free &amp; Standard">
              {#each grouped.free as preset (preset.id ?? preset.name)}
                <option value={preset.id ?? preset.name} selected={(preset.id ?? preset.name) === activePreset}>{preset.name}</option>
              {/each}
            </optgroup>
          {/if}
          {#if grouped.pro.length}
            <optgroup label="GGD &amp; Pro">
              {#each grouped.pro as preset (preset.id ?? preset.name)}
                <option value={preset.id ?? preset.name} selected={(preset.id ?? preset.name) === activePreset}>{preset.name}</option>
              {/each}
            </optgroup>
          {/if}
        </select>
        <button type="button" disabled={!onrebuild || !canRebuild}
          title={canRebuild ? "Rebuild rows and MIDI notes from the loaded drum VST3" : "Load a Drum VST3 instrument first"}
          onclick={() => onrebuild?.()}>Rebuild from instrument</button>
        <button type="button" disabled={!onimport} onclick={() => onimport?.()}>Import…</button>
        <button type="button" disabled={!onexport} onclick={() => onexport?.()}>Save .dawsudrum…</button>
        <button type="button" aria-label="Close" onclick={closeModal}>✕</button>
      </header>
      <p class="dme-hint">Test plays nothing? Set your drum plug-in's note mapping to General MIDI, or use MIDI Learn.</p>
      <div class="dme-table">
        {#each rows as row, index (row.id ?? index)}
          <div class="dme-row">
            <span class="dme-name">{row.name}</span>
            <span class="dme-note">{formatMidiNoteLabel(row.midiNote)}</span>
            <button type="button" onclick={() => ontest?.(index)}>▶ Test</button>
            <button type="button" class:listening={learningRow === index}
              disabled={!onmidilearn}
              title={onmidilearn ? "Listen for next MIDI pad hit" : "Connect a MIDI controller to use MIDI Learn"}
              onclick={() => startLearn(index)}>
              {learningRow === index ? "Listening…" : "MIDI Learn"}
            </button>
            <select aria-label={"Choke group for " + row.name} value={row.chokeGroup ?? ""}
              onchange={e => onsetchoke?.(index, e.currentTarget.value ? Number(e.currentTarget.value) : null)}>
              {#each CHOKE_GROUP_OPTIONS as opt (opt.label)}
                <option value={opt.id ?? ""}>{formatChokeGroup(opt.id)}</option>
              {/each}
            </select>
          </div>
        {/each}
      </div>
    </div>
  </div>
{/if}

<style>
  .dme-backdrop {
    position: fixed;
    inset: 0;
    z-index: 45;
    display: grid;
    place-items: center;
    background: rgba(0, 0, 0, 0.65);
  }
  .dme-hint {
    margin: 0 0 8px;
    color: var(--editor-muted);
    font-size: 12px;
  }
  .dme-modal {
    width: min(720px, 94vw);
    max-height: 82vh;
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 16px;
    border: 1px solid var(--editor-border);
    border-radius: 12px;
    background: var(--editor-panel);
    color: var(--editor-text);
  }
  .dme-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  .dme-head h2 {
    margin: 0 auto 0 0;
    font-size: 15px;
  }
  .dme-table {
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .dme-row {
    display: grid;
    grid-template-columns: 1.4fr 1fr auto auto 72px;
    align-items: center;
    gap: 8px;
    padding: 5px 8px;
    border-radius: 6px;
    background: var(--editor-chrome);
    font-size: 12px;
  }
  .dme-note {
    color: var(--editor-secondary);
    font-variant-numeric: tabular-nums;
  }
  .listening {
    border-color: var(--editor-accent);
    color: var(--editor-accent);
  }
</style>
