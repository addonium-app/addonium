<script lang="ts">
  import { tick } from 'svelte'
  import CircleAlert from '@lucide/svelte/icons/circle-alert'
  import CircleCheck from '@lucide/svelte/icons/circle-check'
  import CircleDashed from '@lucide/svelte/icons/circle-dashed'
  import Triangle from '@lucide/svelte/icons/triangle'
  import LoaderCircle from '@lucide/svelte/icons/loader-circle'
  import type { AppInfo } from './api'
  import {
    checkForUpdates,
    describeLastChecked,
    installAvailableUpdate,
    updates,
  } from './updates.svelte'

  interface Props {
    info: AppInfo | null
  }

  let { info }: Props = $props()

  let panelOpen = $state(false)
  let panel = $state<HTMLDivElement | null>(null)
  let chip = $state<HTMLButtonElement | null>(null)

  const upd = $derived(updates.state)
  const version = $derived(info?.version ?? '')

  /** The chip's tooltip: what we know, and when we last looked. */
  const tooltip = $derived.by(() => {
    const last = `Last checked: ${describeLastChecked(updates.lastChecked)}`
    switch (upd.kind) {
      case 'checking':
        return 'Checking for Addonium updates…'
      case 'current':
        return `Addonium is up to date · ${last}`
      case 'error':
        return `Couldn’t check for updates · ${last}`
      case 'available':
      case 'installing':
        return `Version ${upd.update.version} available`
      default:
        return `Check for Addonium updates · ${last}`
    }
  })

  /** What screen readers hear when the state changes (no per-percent chatter). */
  const announcement = $derived.by(() => {
    switch (upd.kind) {
      case 'checking':
        return 'Checking for Addonium updates…'
      case 'available':
        return `Addonium ${upd.update.version} is available.`
      case 'installing':
        return `Installing Addonium ${upd.update.version}…`
      default:
        return ''
    }
  })

  async function openPanel() {
    panelOpen = true
    await tick()
    panel?.querySelector<HTMLButtonElement>('button.primary')?.focus()
  }

  function closePanel() {
    panelOpen = false
    chip?.focus()
  }

  function install() {
    panelOpen = false
    void installAvailableUpdate()
  }

  function onKeydown(event: KeyboardEvent) {
    if (panelOpen && event.key === 'Escape') closePanel()
  }

  function onPointerDown(event: PointerEvent) {
    if (!panelOpen) return
    const target = event.target as Node
    if (!panel?.contains(target) && !chip?.contains(target)) panelOpen = false
  }

  // Progress ring geometry.
  const RADIUS = 6
  const CIRCUMFERENCE = 2 * Math.PI * RADIUS
</script>

<svelte:window onkeydown={onKeydown} onpointerdown={onPointerDown} />

<footer class="statusbar">
  <!-- Left: the addon check (with its own progress) arrives with #20. -->
  <div class="left"></div>

  <div class="right">
    {#if upd.kind === 'available'}
      <button
        bind:this={chip}
        class="chip update"
        aria-haspopup="dialog"
        aria-expanded={panelOpen}
        title={tooltip}
        onclick={() => {
          if (panelOpen) closePanel()
          else void openPanel()
        }}
      >
        <span class="chip-body">
          <span class="triangle" aria-hidden="true"><Triangle size={11} /></span>
          Update to {upd.update.version}
        </span>
      </button>
    {:else if upd.kind === 'installing'}
      <span
        class="chip update busy"
        aria-busy="true"
        title="{tooltip}. Addonium restarts when it’s done."
      >
        <span class="chip-body">
          {#if upd.percent === null}
            <span class="spin" aria-hidden="true"><LoaderCircle size={14} /></span>
            Installing…
          {:else}
            <svg class="ring" viewBox="0 0 16 16" aria-hidden="true">
              <circle cx="8" cy="8" r={RADIUS} class="track" />
              <circle
                cx="8"
                cy="8"
                r={RADIUS}
                class="value"
                stroke-dasharray={CIRCUMFERENCE}
                stroke-dashoffset={CIRCUMFERENCE * (1 - upd.percent / 100)}
              />
            </svg>
            Installing… {upd.percent}%
          {/if}
        </span>
      </span>
    {:else}
      <button
        bind:this={chip}
        class="chip"
        disabled={upd.kind === 'checking'}
        aria-busy={upd.kind === 'checking'}
        aria-label="Addonium {version}. {tooltip}"
        title={tooltip}
        onclick={() => checkForUpdates()}
      >
        <span class="chip-body">
          {#if upd.kind === 'checking'}
            <span class="spin" aria-hidden="true"><LoaderCircle size={14} /></span>
            Checking…
          {:else}
            <span class="state {upd.kind}" aria-hidden="true">
              {#if upd.kind === 'current'}
                <CircleCheck size={14} />
              {:else if upd.kind === 'error'}
                <CircleAlert size={14} />
              {:else}
                <CircleDashed size={14} />
              {/if}
            </span>
            Addonium {version}
          {/if}
        </span>
      </button>
    {/if}
  </div>

  <span class="sr-only" role="status">{announcement}</span>
</footer>

{#if panelOpen && upd.kind === 'available'}
  <div
    class="panel"
    bind:this={panel}
    role="dialog"
    aria-labelledby="update-title"
    aria-describedby="update-notes"
  >
    <h2 id="update-title">Addonium {upd.update.version} is available</h2>
    <p class="current">You have {version}.</p>
    <div class="notes" id="update-notes">
      {upd.update.notes ?? 'No release notes were published for this version.'}
    </div>
    <p class="hint">
      Addonium restarts when the update is installed. You can keep working meanwhile.
    </p>
    <div class="actions">
      <button onclick={closePanel}>Later</button>
      <button class="primary" onclick={install}>Install now</button>
    </div>
  </div>
{/if}

<style>
  /* Under the main pane only; the sidebar runs the full height of the window. */
  .statusbar {
    grid-column: 2;
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: 28px;
    padding: 0 10px;
    border-top: 1px solid var(--border);
    background: var(--sidebar);
    font-size: 12px;
    color: var(--muted);
    -webkit-user-select: none;
    user-select: none;
  }

  .right {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  /* The chip is a fixed-height box; the inner body lays out icon and text. */
  .chip {
    display: inline-block;
    height: 20px;
    padding: 0 8px;
    border: 0;
    border-radius: 10px;
    background: none;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }

  .chip-body {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 20px;
    line-height: 1;
    white-space: nowrap;
  }

  /* Optical alignment: the text is mostly lowercase, so its visual centre sits about 1px
     below its box's centre; an exactly centred icon looks too high (measured in WebKit, #133).
     `top`, not a transform: the spinner animates its transform. */
  .chip-body > [aria-hidden='true'] {
    position: relative;
    top: 1px;
  }

  button.chip:hover:not(:disabled) {
    background: color-mix(in srgb, var(--fg) 8%, transparent);
    color: var(--fg);
  }

  .chip:disabled {
    cursor: default;
  }

  .chip.update {
    background: color-mix(in srgb, var(--accent-2) 22%, transparent);
    color: color-mix(in srgb, var(--accent-2) 70%, var(--fg));
    font-weight: 600;
  }

  button.chip.update:hover {
    background: color-mix(in srgb, var(--accent-2) 32%, transparent);
  }

  .busy {
    cursor: progress;
  }

  .state {
    display: inline-flex;
  }

  /* Unknown: muted. Up to date: the accent. Check failed: a soft red. */
  .state.current {
    color: var(--accent);
  }

  .state.error {
    color: #d9534f;
  }

  .triangle {
    display: inline-flex;
  }

  .triangle :global(svg) {
    fill: currentColor;
  }

  .spin {
    display: inline-flex;
    animation: spin 0.9s linear infinite;
  }

  .ring {
    width: 14px;
    height: 14px;
    transform: rotate(-90deg);
  }

  .ring circle {
    fill: none;
    stroke-width: 2.5;
  }

  .ring .track {
    stroke: color-mix(in srgb, currentColor 25%, transparent);
  }

  .ring .value {
    stroke: currentColor;
    stroke-linecap: round;
    transition: stroke-dashoffset 200ms linear;
  }

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .spin {
      animation-duration: 2.4s;
    }

    .ring .value {
      transition: none;
    }
  }

  .panel {
    position: fixed;
    right: 10px;
    bottom: 36px;
    width: 340px;
    padding: 14px 16px;
    border-radius: 12px;
    background: var(--surface);
    border: 1px solid var(--border);
    box-shadow: 0 12px 32px rgb(0 0 0 / 0.2);
    z-index: 50;
  }

  .panel h2 {
    margin: 0 0 2px;
    font-size: 15px;
  }

  .current,
  .hint {
    margin: 0 0 8px;
    font-size: 12px;
    color: var(--muted);
  }

  .notes {
    max-height: 180px;
    overflow: auto;
    margin: 0 0 8px;
    white-space: pre-line;
    font-size: 13px;
  }

  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }

  .actions button {
    font: inherit;
    font-size: 13px;
    padding: 5px 12px;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--fg);
    cursor: pointer;
  }

  .actions button.primary {
    background: var(--accent);
    border-color: var(--accent);
    color: #fff;
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
    white-space: nowrap;
  }
</style>
