<script lang="ts">
  import { onMount } from 'svelte'
  import Gamepad2 from '@lucide/svelte/icons/gamepad-2'
  import EmptyState from './EmptyState.svelte'
  import GameIcon from './GameIcon.svelte'
  import { launcherGames, type GameVersion } from './api'

  let games = $state<GameVersion[] | null>(null)
  let error = $state<string | null>(null)

  function addonText(g: GameVersion): string {
    return g.addonFolders === 1 ? '1 addon' : `${String(g.addonFolders)} addons`
  }

  onMount(async () => {
    try {
      games = await launcherGames()
    } catch (e) {
      error = typeof e === 'string' ? e : 'Discovery failed.'
    }
  })
</script>

{#if error}
  <p class="error" role="alert">Couldn't read your World of Warcraft folder: {error}</p>
{:else if games === null}
  <p class="muted loading">Looking for World of Warcraft…</p>
{:else if games.length === 0}
  <div class="pane-body">
    <EmptyState
      icon={Gamepad2}
      title="No World of Warcraft found"
      text="Addonium looked in /Applications/World of Warcraft. Adding other locations comes in a later update."
    />
  </div>
{:else}
  <ul class="tiles">
    {#each games as g (g.folder)}
      {@const inactive = g.state !== 'installed'}
      <li class="tile" class:inactive title={inactive ? 'Not active in Battle.net' : undefined}>
        <GameIcon folder={g.folder} size={128} />
        <span class="name">{g.label}</span>
        <span class="count">{addonText(g)}</span>
        {#if inactive}<span class="visually-hidden">Not active in Battle.net</span>{/if}
      </li>
    {/each}
  </ul>
{/if}

<style>
  .tiles {
    list-style: none;
    margin: 32px 0 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(168px, 1fr));
    gap: 28px 16px;
  }

  .tile {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    text-align: center;
  }

  .tile :global(img),
  .tile :global(.fallback) {
    margin-bottom: 8px;
    filter: drop-shadow(0 6px 14px rgb(0 0 0 / 0.18));
  }

  .tile.inactive {
    filter: grayscale(1);
    opacity: 0.45;
  }

  .name {
    font-weight: 600;
    font-size: 15px;
  }

  .count {
    color: var(--muted);
    font-size: 13px;
  }

  .loading {
    margin-top: 24px;
  }

  .error {
    margin-top: 24px;
    color: #c0392b;
  }

  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
