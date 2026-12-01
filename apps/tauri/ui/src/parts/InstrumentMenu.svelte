<script>
  // The instrument list a piano slot opens (Cubase-like): instruments in groups, the one playing
  // ticked, then a few actions. It drops down under `anchor` and closes on Escape or a click outside.
  let {
    open = false,
    anchor = null,
    label = "Instruments",
    status = "",
    groups = [],
    actions = [],
    onpick = null,
    onaction = null,
    onclose = null,
  } = $props();

  let menu = $state(null);
  let openUp = $state(false);
  let top = $state(0);
  let bottom = $state(0);
  let left = $state(0);
  let maxHeight = $state(560);

  // Under the slot, or above it when the slot sits low (the Inspector's): never past the window.
  // Opening upward anchors via `bottom` so a short list rests right above the slot instead of floating.
  $effect(() => {
    if (!open || !anchor?.getBoundingClientRect) return;
    const r = anchor.getBoundingClientRect();
    const height = globalThis.innerHeight ?? 1080;
    const below = height - r.bottom - 12, above = r.top - 12;
    maxHeight = Math.round(Math.min(560, Math.max(below, above)));
    openUp = below < Math.min(560, above);
    top = Math.round(r.bottom + 4);
    bottom = Math.round(height - r.top + 4);
    left = Math.round(Math.max(8, Math.min(r.left, (globalThis.innerWidth ?? 1920) - 340)));
  });

  function outside(event) {
    if (!open) return;
    if (menu?.contains?.(event.target) || anchor?.contains?.(event.target)) return;
    onclose?.();
  }

  function key(event) {
    if (open && event.key === "Escape") {
      event.stopPropagation();
      onclose?.();
    }
  }
</script>

<svelte:window onpointerdown={outside} onkeydowncapture={key} />

{#if open}
  <div class="inst-menu" role="menu" aria-label={label} bind:this={menu}
    style:top={openUp ? null : `${top}px`} style:bottom={openUp ? `${bottom}px` : null}
    style:left="{left}px" style:max-height="{maxHeight}px">
    {#if status}<p class="inst-status" aria-live="polite">{status}</p>{/if}
    {#each groups as group (group.title)}
      <p class="inst-group">{group.title}</p>
      {#each group.items as item (item.key)}
        <button type="button" role="menuitemradio" class="inst-item" aria-checked={item.active ? "true" : "false"}
          disabled={item.disabled} onclick={() => onpick?.(item)}>
          <span class="inst-tick" aria-hidden="true">{item.active ? "✓" : ""}</span>
          <span class="inst-name">{item.name}</span>
          {#if item.detail}<small>{item.detail}</small>{/if}
        </button>
      {:else}
        <p class="inst-empty">{group.empty ?? "None yet"}</p>
      {/each}
    {/each}
    {#if actions.length}
      <!-- Pinned to the list's bottom edge, so a long instrument list never hides them. -->
      <div class="inst-actions">
        {#each actions as action (action.key)}
          <button type="button" role="menuitem" class="inst-action" disabled={action.disabled}
            onclick={() => onaction?.(action.key)}>{action.label}</button>
        {/each}
      </div>
    {/if}
  </div>
{/if}

<style>
  .inst-menu {
    position: fixed;
    z-index: 60;
    width: 320px;
    overflow: auto;
    padding: 6px;
    border: 1px solid var(--editor-border);
    border-radius: 8px;
    background: var(--editor-panel);
    color: var(--editor-text);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.45);
    font-size: 12px;
  }
  .inst-status {
    margin: 2px 6px 6px;
    color: var(--editor-muted);
    font-size: 11px;
  }
  .inst-group {
    margin: 6px 6px 2px;
    color: var(--editor-muted);
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .inst-empty {
    margin: 2px 6px 4px 28px;
    color: var(--editor-muted);
    font-size: 11px;
  }
  .inst-item, .inst-action {
    display: flex;
    align-items: baseline;
    gap: 6px;
    width: 100%;
    min-height: 26px;
    padding: 4px 6px;
    border: 0;
    border-radius: 5px;
    background: transparent;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .inst-action { padding-left: 28px; }
  .inst-item:hover:not(:disabled), .inst-action:hover:not(:disabled),
  .inst-item:focus-visible, .inst-action:focus-visible {
    background: var(--editor-selected);
    outline: none;
  }
  .inst-item[aria-checked="true"] { color: var(--editor-accent); font-weight: 600; }
  .inst-item:disabled, .inst-action:disabled { opacity: 0.5; cursor: default; }
  .inst-tick { width: 16px; flex: none; text-align: center; }
  .inst-name { flex: 1 1 auto; }
  .inst-item small { color: var(--editor-muted); font-size: 10px; font-weight: 400; }
  .inst-actions {
    position: sticky;
    bottom: -6px;
    margin: 6px -6px -6px;
    padding: 4px 6px 6px;
    border-top: 1px solid var(--editor-border);
    background: var(--editor-panel);
  }
</style>
