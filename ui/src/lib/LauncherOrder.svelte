<script lang="ts">
  import { onMount } from 'svelte'
  import ChevronDown from '@lucide/svelte/icons/chevron-down'
  import ChevronUp from '@lucide/svelte/icons/chevron-up'
  import GameIcon from './GameIcon.svelte'
  import { launcherGames, setLauncherOrder, type GameVersion } from './api'

  let games = $state<GameVersion[]>([])
  let error = $state<string | null>(null)

  onMount(async () => {
    try {
      games = await launcherGames()
    } catch {
      error = "Couldn't read your game versions."
    }
  })

  async function move(index: number, by: -1 | 1) {
    const target = index + by
    const moved = games[index]
    const other = games[target]
    if (!moved || !other) return
    const next = [...games]
    next[index] = other
    next[target] = moved
    const previous = games
    games = next
    try {
      await setLauncherOrder(next.map((g) => g.folder))
      error = null
    } catch {
      games = previous
      error = "Couldn't save the order. Try again."
    }
  }
</script>

{#if error}
  <p class="error" role="alert">{error}</p>
{/if}
{#if games.length === 0 && !error}
  <p class="muted">No game versions found.</p>
{:else}
  <ol class="order">
    {#each games as g, i (g.folder)}
      <li>
        <GameIcon folder={g.folder} size={28} />
        <span class="name">{g.label}</span>
        {#if g.state !== 'installed'}<span class="hint">Not active</span>{/if}
        <span class="buttons">
          <button
            onclick={() => move(i, -1)}
            disabled={i === 0}
            aria-label="Move {g.label} up"
            title="Move up"
          >
            <ChevronUp size={16} />
          </button>
          <button
            onclick={() => move(i, 1)}
            disabled={i === games.length - 1}
            aria-label="Move {g.label} down"
            title="Move down"
          >
            <ChevronDown size={16} />
          </button>
        </span>
      </li>
    {/each}
  </ol>
{/if}

<style>
  .order {
    list-style: none;
    margin: 0;
    padding: 0;
    border-radius: 10px;
    background: var(--surface);
    border: 1px solid var(--border);
  }

  li {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 12px;
  }

  li + li {
    border-top: 1px solid var(--border);
  }

  .name {
    font-weight: 500;
  }

  .hint {
    font-size: 12px;
    color: var(--muted);
  }

  .buttons {
    margin-left: auto;
    display: flex;
    gap: 4px;
  }

  button {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    padding: 0;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--fg);
    cursor: pointer;
  }

  button:disabled {
    opacity: 0.35;
    cursor: default;
  }

  .error {
    color: #c0392b;
    margin: 0 0 8px;
  }
</style>
