<script lang="ts">
  import { onMount } from 'svelte'
  import FolderSearch from '@lucide/svelte/icons/folder-search'
  import History from '@lucide/svelte/icons/history'
  import LoaderCircle from '@lucide/svelte/icons/loader-circle'
  import SearchX from '@lucide/svelte/icons/search-x'
  import EmptyState from './EmptyState.svelte'
  import {
    importSummary,
    knownManagers,
    setUseImports,
    type KnownManager,
    type ManagerSummary,
  } from './api'

  interface Props {
    /** Whether the user allowed looking and the look finished; setup's button reads "Skip" until then. */
    looked?: boolean
  }

  let { looked = $bindable(false) }: Props = $props()

  /** Nothing is read from other managers' folders until the user clicks (#129). */
  type Phase = 'ask' | 'looking' | 'done' | 'error'
  let phase = $state<Phase>('ask')
  let known = $state<KnownManager[]>([])
  let managers = $state<ManagerSummary[]>([])
  let use = $state(true)
  let error = $state<string | null>(null)

  onMount(async () => {
    looked = false
    try {
      // Names and locations only; reads nothing from disk.
      known = await knownManagers()
    } catch {
      known = []
    }
  })

  const knownNames = $derived(known.map((k) => k.name).join(' and '))

  async function look() {
    phase = 'looking'
    error = null
    try {
      managers = await importSummary()
      if (managers.length > 0) {
        // Using local records makes no network call; propose it, saved as a visible choice.
        use = true
        await setUseImports(true)
      }
      phase = 'done'
      looked = true
    } catch {
      phase = 'error'
    }
  }

  async function change(on: boolean) {
    const previous = use
    use = on
    error = null
    try {
      await setUseImports(on)
    } catch {
      use = previous
      error = 'Couldn’t save that change.'
    }
  }

  function breakdown(m: ManagerSummary): string {
    const parts: string[] = []
    if (m.wago > 0) parts.push(`${String(m.wago)} from Wago`)
    if (m.curseforge > 0) parts.push(`${String(m.curseforge)} from CurseForge`)
    if (m.wowinterface > 0) parts.push(`${String(m.wowinterface)} from WoWInterface`)
    return parts.join(' · ')
  }
</script>

{#if phase === 'ask' || phase === 'looking' || phase === 'error'}
  <div class="ask">
    <button class="primary" disabled={phase === 'looking'} onclick={look}>
      {#if phase === 'looking'}
        <span class="spin" aria-hidden="true"><LoaderCircle size={16} /></span>
        Looking…
      {:else}
        <FolderSearch size={16} aria-hidden="true" />
        Allow Addonium to look for other addon managers
      {/if}
    </button>
    <p class="note">Not using another manager? Click <strong>Skip</strong>.</p>
    <!-- The details are for the curious; most players only need the button (#129). -->
    <details class="where">
      <summary>Where does Addonium look?</summary>
      <p>
        If you used {knownNames || 'another addon manager'} before, Addonium can use its records of where
        your addons came from. It only looks if you allow it, and only in these places:
      </p>
      <ul class="places">
        {#each known as k (k.name)}
          <li><strong>{k.name}</strong> <span class="mono">{k.location}</span></li>
        {/each}
      </ul>
    </details>
    {#if phase === 'error'}
      <p class="error" role="alert">Couldn’t look for other addon managers. Try again.</p>
    {/if}
  </div>
{:else if managers.length === 0}
  <EmptyState
    icon={SearchX}
    title="No other addon managers found"
    text={`Addonium looked for ${knownNames || 'other addon managers'} and found nothing to import. Continue to the next step.`}
  />
{:else}
  <div class="managers">
    {#each managers as m (m.name)}
      <section class="manager">
        <span class="art" aria-hidden="true"><History size={22} /></span>
        <div>
          <h3>{m.name}</h3>
          <p>
            Knows where {m.addons} of your addons came from, in {m.gameVersions} game version{m.gameVersions ===
            1
              ? ''
              : 's'}.
          </p>
          {#if breakdown(m)}<p class="muted">{breakdown(m)}</p>{/if}
        </div>
      </section>
    {/each}
  </div>

  <label class="toggle">
    <input type="checkbox" checked={use} onchange={(e) => change(e.currentTarget.checked)} />
    Use these records to recognise my addons
  </label>
  <p class="note">
    Addonium only reads the list of your addons and where each came from. It changes nothing in
    {managers.length === 1 ? managers[0]?.name : 'those apps'}, and never reads their other settings
    (such as your keys). With these records, Addonium can tell exactly which addon each folder is,
    even for builds it couldn’t recognise from the files alone.
  </p>

  {#if error}<p class="error" role="alert">{error}</p>{/if}
{/if}

<style>
  .managers {
    display: grid;
    gap: 10px;
    max-width: 780px;
    margin-bottom: 16px;
  }

  .manager {
    display: grid;
    grid-template-columns: 40px 1fr;
    gap: 14px;
    align-items: center;
    padding: 12px 16px;
    border-radius: 10px;
    border: 1px solid var(--border);
    background: var(--surface);
  }

  .art {
    display: grid;
    place-items: center;
    width: 40px;
    height: 40px;
    border-radius: 10px;
    background: color-mix(in srgb, var(--accent) 16%, transparent);
    color: var(--accent);
  }

  h3 {
    margin: 0 0 2px;
    font-size: 15px;
  }

  p {
    margin: 0;
  }

  .muted {
    color: var(--muted);
    font-size: 13px;
  }

  .toggle {
    display: flex;
    align-items: center;
    gap: 8px;
    font-weight: 500;
  }

  .note {
    max-width: 780px;
    margin-top: 6px;
    font-size: 13px;
    color: var(--muted);
  }

  .error {
    color: #c0392b;
    margin-top: 10px;
  }

  .ask {
    max-width: 780px;
  }

  .ask .note {
    margin: 10px 0 0;
  }

  .where {
    margin-top: 18px;
    font-size: 13px;
  }

  .where summary {
    cursor: pointer;
    color: var(--muted);
    width: fit-content;
  }

  .where summary:hover {
    color: var(--fg);
  }

  .where p {
    margin: 8px 0;
  }

  .places {
    margin: 0;
    padding: 12px 16px;
    list-style: none;
    display: grid;
    gap: 6px;
    border-radius: 10px;
    border: 1px solid var(--border);
    background: var(--surface);
  }

  .places .mono {
    margin-left: 8px;
    font-family: ui-monospace, monospace;
    font-size: 12px;
    color: var(--muted);
  }

  button.primary {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    font: inherit;
    font-weight: 600;
    padding: 8px 16px;
    border-radius: 8px;
    border: 1px solid var(--accent);
    background: var(--accent);
    color: white;
    cursor: pointer;
  }

  button.primary:disabled {
    cursor: progress;
    opacity: 0.8;
  }

  .spin {
    display: inline-flex;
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
</style>
