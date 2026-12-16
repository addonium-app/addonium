<script lang="ts">
  import LauncherOrder from './LauncherOrder.svelte'
  import PreferenceSettings from './PreferenceSettings.svelte'
  import SourceSetup from './SourceSetup.svelte'
  import { checkForUpdate, installUpdate, type AppInfo, type UpdateInfo } from './api'

  interface Props {
    info: AppInfo | null
    upcoming: string[]
    /** Runs first-time setup again. */
    onRunSetup: () => void
  }

  let { info, upcoming, onRunSetup }: Props = $props()

  type UpdateState =
    | { kind: 'idle' }
    | { kind: 'checking' }
    | { kind: 'current' }
    | { kind: 'available'; update: UpdateInfo }
    | { kind: 'installing'; update: UpdateInfo }
    | { kind: 'error'; message: string }

  let state = $state<UpdateState>({ kind: 'idle' })

  // Only ever runs because the user clicked (hard rule 8; automatic checks arrive with #46).
  async function check() {
    state = { kind: 'checking' }
    try {
      const update = await checkForUpdate()
      state = update ? { kind: 'available', update } : { kind: 'current' }
    } catch {
      state = {
        kind: 'error',
        message: "Couldn't reach addonium.app. Check your connection and try again.",
      }
    }
  }

  async function install(update: UpdateInfo) {
    state = { kind: 'installing', update }
    try {
      await installUpdate() // restarts the app on success
    } catch {
      state = { kind: 'error', message: 'The update could not be installed. Try again later.' }
    }
  }
</script>

<section class="group">
  <h2>Software update</h2>
  <div class="row">
    <div>
      <div class="label">Addonium {info?.version ?? ''}</div>
      <div class="status" role="status">
        {#if state.kind === 'checking'}
          Checking for updates…
        {:else if state.kind === 'current'}
          You're up to date.
        {:else if state.kind === 'available'}
          Version {state.update.version} is available.
        {:else if state.kind === 'installing'}
          Installing version {state.update.version}. Addonium will restart.
        {:else if state.kind === 'error'}
          {state.message}
        {:else}
          Check for a new version at any time.
        {/if}
      </div>
    </div>
    {#if state.kind === 'available'}
      {@const update = state.update}
      <button class="primary" onclick={() => install(update)}>Install and restart</button>
    {:else}
      <button onclick={check} disabled={state.kind === 'checking' || state.kind === 'installing'}>
        Check for updates
      </button>
    {/if}
  </div>
  {#if state.kind === 'available' && state.update.notes}
    <p class="notes">{state.update.notes}</p>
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
