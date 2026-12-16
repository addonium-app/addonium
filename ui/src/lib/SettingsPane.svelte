<script module lang="ts">
  type Tab = 'general' | 'sources' | 'launcher' | 'backups'

  /** The tab Settings reopens on (for this session). */
  let remembered = 'general' as Tab
</script>

<script lang="ts">
  import { tick } from 'svelte'
  import LoaderCircle from '@lucide/svelte/icons/loader-circle'
  import LauncherOrder from './LauncherOrder.svelte'
  import PreferenceSettings from './PreferenceSettings.svelte'
  import SourceSetup from './SourceSetup.svelte'
  import type { AppInfo } from './api'
  import {
    checkForUpdates,
    describeLastChecked,
    installAvailableUpdate,
    updates,
  } from './updates.svelte'

  interface Props {
    info: AppInfo | null
    /** Runs first-time setup again. */
    onRunSetup: () => void
  }

  let { info, onRunSetup }: Props = $props()

  const upd = $derived(updates.state)

  const tabs: { id: Tab; label: string }[] = [
    { id: 'general', label: 'General' },
    { id: 'sources', label: 'Sources' },
    { id: 'launcher', label: 'Launcher' },
    { id: 'backups', label: 'Backups & sync' },
  ]

  let active = $state<Tab>(remembered)
  let tabButtons = $state<HTMLButtonElement[]>([])

  function select(tab: Tab) {
    active = tab
    remembered = tab
  }

  /** Arrow keys move between tabs (and select them), as in native segmented controls. */
  async function onTabKeydown(event: KeyboardEvent, index: number) {
    const last = tabs.length - 1
    const next =
      event.key === 'ArrowRight'
        ? (index + 1) % tabs.length
        : event.key === 'ArrowLeft'
          ? (index + last) % tabs.length
          : event.key === 'Home'
            ? 0
            : event.key === 'End'
              ? last
              : null
    if (next === null) return
    event.preventDefault()
    const tab = tabs[next]
    if (!tab) return
    select(tab.id)
    await tick()
    tabButtons[next]?.focus()
  }
</script>

<div class="tabs" role="tablist" aria-label="Settings">
  {#each tabs as tab, i (tab.id)}
    <button
      bind:this={tabButtons[i]}
      role="tab"
      id="tab-{tab.id}"
      aria-selected={active === tab.id}
      aria-controls="panel-{tab.id}"
      tabindex={active === tab.id ? 0 : -1}
      class:selected={active === tab.id}
      onclick={() => {
        select(tab.id)
      }}
      onkeydown={(e) => onTabKeydown(e, i)}
    >
      {tab.label}
    </button>
  {/each}
</div>

<div class="panel" role="tabpanel" id="panel-{active}" aria-labelledby="tab-{active}">
  {#if active === 'general'}
    <section class="group">
      <h2>Software update</h2>
      <div class="row">
        <div>
          <div class="label">Addonium {info?.version ?? ''}</div>
          <div class="status">
            {#if upd.kind === 'checking'}
              Checking for updates…
            {:else if upd.kind === 'current'}
              You’re up to date. Last checked {describeLastChecked(updates.lastChecked)}.
            {:else if upd.kind === 'available'}
              Version {upd.update.version} is available.
            {:else if upd.kind === 'installing'}
              Installing version {upd.update.version}{upd.percent === null
                ? '…'
                : ` (${String(upd.percent)}%)`}. Addonium will restart.
            {:else if upd.kind === 'error'}
              {upd.message}
            {:else}
              Last checked: {describeLastChecked(updates.lastChecked)}.
            {/if}
          </div>
        </div>
        {#if upd.kind === 'available'}
          <button class="primary" onclick={() => installAvailableUpdate()}>
            Install and restart
          </button>
        {:else}
          <button
            onclick={() => checkForUpdates()}
            disabled={upd.kind === 'checking' || upd.kind === 'installing'}
            aria-busy={upd.kind === 'checking'}
          >
            {#if upd.kind === 'checking'}
              <span class="spin" aria-hidden="true"><LoaderCircle size={14} /></span>
              Checking…
            {:else}
              Check for updates
            {/if}
          </button>
        {/if}
      </div>
      {#if upd.kind === 'available' && upd.update.notes}
        <p class="notes">{upd.update.notes}</p>
      {/if}
    </section>

    <section class="group">
      <h2>Automatic checks</h2>
      <p class="hint">Off unless you switch them on. Addonium never installs anything by itself.</p>
      <PreferenceSettings sections={['appUpdates', 'addonUpdates']} />
    </section>

    <section class="group">
      <h2>Display</h2>
      <PreferenceSettings sections={['advanced']} />
    </section>

    <section class="group">
      <h2>Setup</h2>
      <div class="row">
        <div>
          <div class="label">First-time setup</div>
          <div class="status">Go through the setup steps again.</div>
        </div>
        <button onclick={onRunSetup}>Run setup again</button>
      </div>
    </section>
  {:else if active === 'sources'}
    <section class="group">
      <p class="hint">Where Addonium finds and updates addons, preferred first.</p>
      <SourceSetup />
    </section>
  {:else if active === 'launcher'}
    <section class="group">
      <h2>Launcher order</h2>
      <p class="hint">The order of the game icons in the Launcher.</p>
      <LauncherOrder />
    </section>

    <section class="group">
      <h2>Launching</h2>
      <PreferenceSettings sections={['beforeLaunch']} />
    </section>
  {:else}
    <section class="group">
      <PreferenceSettings sections={['backups', 'sync']} />
    </section>
  {/if}
</div>

<style>
  .tabs {
    display: inline-flex;
    align-self: flex-start;
    gap: 2px;
    margin-top: 20px;
    padding: 3px;
    border-radius: 9px;
    background: color-mix(in srgb, var(--fg) 7%, transparent);
  }

  .tabs button {
    padding: 5px 16px;
    border: 0;
    border-radius: 7px;
    background: none;
    color: var(--fg);
    font: inherit;
    font-weight: 500;
    cursor: pointer;
  }

  .tabs button:hover:not(.selected) {
    background: color-mix(in srgb, var(--fg) 6%, transparent);
  }

  .tabs button.selected {
    background: var(--surface);
    box-shadow:
      0 1px 2px rgb(0 0 0 / 0.12),
      0 0 0 0.5px rgb(0 0 0 / 0.06);
  }

  .tabs button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }

  .panel {
    padding-bottom: 24px;
  }

  /* One width for every section, so cards line up across tabs. */
  .group {
    max-width: 820px;
    margin-top: 24px;
  }

  h2 {
    margin: 0 0 10px;
    font-size: 13px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--muted);
  }

  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 14px 16px;
    border-radius: 10px;
    background: var(--surface);
    border: 1px solid var(--border);
  }

  .label {
    font-weight: 600;
  }

  .status {
    color: var(--muted);
    font-size: 13px;
  }

  button {
    flex-shrink: 0;
    font: inherit;
    padding: 6px 14px;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--fg);
    cursor: pointer;
  }

  button:disabled {
    opacity: 0.6;
    cursor: default;
  }

  .spin {
    display: inline-flex;
    vertical-align: -2px;
    animation: spin 0.9s linear infinite;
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
  }

  button.primary {
    background: var(--accent);
    border-color: var(--accent);
    color: #fff;
  }

  .hint {
    margin: -4px 0 10px;
    color: var(--muted);
    font-size: 13px;
  }

  .notes {
    white-space: pre-line;
    color: var(--muted);
    font-size: 13px;
    margin: 10px 2px 0;
  }
</style>
