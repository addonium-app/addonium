<script lang="ts">
  // The game version chips, "Update all game versions" and the search box.
  import LoaderCircle from '@lucide/svelte/icons/loader-circle'
  import Search from '@lucide/svelte/icons/search'
  import GameIcon from '../GameIcon.svelte'
  import { usePane } from './pane.svelte'

  const pane = usePane()
</script>

<div class="toolbar">
  {#if pane.games}
    <div class="switcher" role="group" aria-label="Game version">
      {#each pane.games as g (g.folder)}
        <button
          class:selected={g.folder === pane.selected}
          aria-pressed={g.folder === pane.selected}
          onclick={() => {
            pane.selectGame(g.folder)
          }}
        >
          <GameIcon folder={g.folder} size={20} />
          {g.label}
          {#if pane.elsewhere[g.folder]}
            <span class="count" title="Updates found when Addonium started">
              {pane.elsewhere[g.folder]}
              <span class="visually-hidden">
                {pane.elsewhere[g.folder] === 1 ? 'update' : 'updates'}
              </span>
            </span>
          {/if}
        </button>
      {/each}
    </div>
    {#if pane.games.length > 1}
      <button
        class="all-versions"
        disabled={pane.allVersions !== null || pane.checking || pane.busyUpdating}
        onclick={() => pane.updateEverywhere()}
        aria-live="polite"
        title="Check every game version for updates, then update them"
      >
        {#if pane.allVersions}
          <span class="spin" aria-hidden="true"><LoaderCircle size={14} /></span>
          {pane.allVersionsText(pane.allVersions)}
        {:else}
          Update all game versions
        {/if}
      </button>
    {/if}
  {/if}
  <div class="views" role="group" aria-label="Show">
    <button
      class:selected={pane.view === 'installed'}
      aria-pressed={pane.view === 'installed'}
      onclick={() => (pane.view = 'installed')}
    >
      Installed
    </button>
    <button
      class:selected={pane.view === 'find'}
      aria-pressed={pane.view === 'find'}
      onclick={() => (pane.view = 'find')}
    >
      Find more
    </button>
  </div>
  {#if pane.view === 'installed'}
    <label class="search">
      <Search size={14} aria-hidden="true" />
      <span class="visually-hidden">Search addons</span>
      <input type="search" placeholder="Search" bind:value={pane.query} />
    </label>
  {/if}
</div>
