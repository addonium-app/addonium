<script lang="ts">
  import { onMount } from 'svelte'
  import History from '@lucide/svelte/icons/history'
  import { setUseImports, useImports, type ManagerSummary } from './api'

  interface Props {
    managers: ManagerSummary[]
  }

  let { managers }: Props = $props()

  let use = $state(true)
  let error = $state<string | null>(null)

  onMount(async () => {
    try {
      const saved = await useImports()
      if (saved === null) {
        // Using local records makes no network call; propose it, saved as a visible choice.
        await setUseImports(true)
      } else {
        use = saved
      }
    } catch {
      error = 'Couldn’t read this setting.'
    }
  })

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
</style>
