<script lang="ts">
  import { onMount } from 'svelte'
  import { getAppInfo, type AppInfo } from './lib/api'

  type Pane = 'launcher' | 'addons' | 'news'
  const panes: { id: Pane; label: string; blurb: string }[] = [
    { id: 'launcher', label: 'Launcher', blurb: 'Launch each game version through Battle.net.' },
    { id: 'addons', label: 'Addons', blurb: 'Your addons from every source, in one list.' },
    { id: 'news', label: 'News', blurb: 'Headlines for the game versions you play.' },
  ]

  let active = $state<Pane>('addons')
  let info = $state<AppInfo | null>(null)
  const current = $derived(panes.find((p) => p.id === active) ?? panes[0])

  onMount(async () => {
    try {
      info = await getAppInfo()
    } catch {
      // Running in a plain browser (vite dev without Tauri): no backend to ask.
      info = null
    }
  })
</script>

<div class="shell">
  <nav class="sidebar" aria-label="Panes">
    <div class="brand">Addonium</div>
    {#each panes as pane (pane.id)}
      <button
        class:active={pane.id === active}
        aria-current={pane.id === active ? 'page' : undefined}
        onclick={() => (active = pane.id)}
      >
        {pane.label}
      </button>
    {/each}
    <footer class="version">
      {#if info}{info.name} {info.version}{:else}Addonium{/if}
    </footer>
  </nav>

  <main class="pane">
    {#if current}
      <h1>{current.label}</h1>
      <p class="muted">{current.blurb}</p>
      <p class="placeholder">Nothing here yet. This pane arrives in a later milestone.</p>
    {/if}
  </main>
</div>
