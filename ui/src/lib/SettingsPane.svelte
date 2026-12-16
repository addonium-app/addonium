<script lang="ts">
  import LauncherOrder from './LauncherOrder.svelte'
  import PreferenceSettings from './PreferenceSettings.svelte'
  import SourceSetup from './SourceSetup.svelte'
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
    upcoming: string[]
    /** Runs first-time setup again. */
    onRunSetup: () => void
  }

  let { info, upcoming, onRunSetup }: Props = $props()

  const upd = $derived(updates.state)
</script>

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
      <button class="primary" onclick={() => installAvailableUpdate()}>Install and restart</button>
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

<section class="group wide">
  <h2>Sources</h2>
  <p class="hint">Where Addonium finds and updates addons, preferred first.</p>
  <SourceSetup />
</section>

<section class="group wide">
  <h2>Preferences</h2>
  <PreferenceSettings />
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

<section class="group">
  <h2>Launcher order</h2>
  <p class="hint">The order of the game icons in the Launcher.</p>
  <LauncherOrder />
</section>

{#if upcoming.length > 0}
  <section class="group">
    <h2>Coming later</h2>
    <ul class="upcoming">
      {#each upcoming as item (item)}
        <li>{item}</li>
      {/each}
    </ul>
  </section>
{/if}

<style>
  .group {
    max-width: 640px;
    margin-top: 28px;
  }

  .group.wide {
    max-width: 820px;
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

  .upcoming {
    margin: 0;
    padding-left: 18px;
    color: var(--muted);
  }

  .upcoming li + li {
    margin-top: 4px;
  }
</style>
