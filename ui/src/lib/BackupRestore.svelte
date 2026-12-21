<script lang="ts">
  import { onMount } from 'svelte'
  import { restoreWtfBackup, wtfBackups, type GameBackups, type WtfBackup } from './api'
  import { toast } from './toast.svelte'

  let games = $state<GameBackups[] | null>(null)
  let error = $state<string | null>(null)

  /** The backup whose "quit the game first" question is showing, and the one being restored. */
  let confirming = $state<string | null>(null)
  let restoring = $state<string | null>(null)

  const key = (g: GameBackups, b: WtfBackup) => `${g.gameFolder}/${b.file}`

  const dateTime = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' })

  const sizeText = (n: number) =>
    n < 1024 * 1024
      ? `${String(Math.max(1, Math.round(n / 1024)))} KB`
      : n < 1024 * 1024 * 1024
        ? `${String(Math.round(n / (1024 * 1024)))} MB`
        : `${(n / (1024 * 1024 * 1024)).toFixed(1)} GB`

  async function load() {
    try {
      games = await wtfBackups()
      error = null
    } catch (e) {
      error = typeof e === 'string' ? e : 'Couldn’t read your backups.'
    }
  }

  onMount(load)

  async function restore(g: GameBackups, b: WtfBackup) {
    if (restoring) return
    restoring = key(g, b)
    try {
      const taken = await restoreWtfBackup(g.gameFolder, b.file)
      toast(
        `Restored ${g.label}’s addon settings from ${dateTime.format(b.takenMs)}.` +
          (taken ? ' The settings you had are in a new backup.' : ''),
      )
    } catch (e) {
      toast(
        typeof e === 'string' ? e : 'Couldn’t restore the backup. Nothing was changed.',
        'error',
      )
    } finally {
      restoring = null
      confirming = null
      await load()
    }
  }
</script>

{#if error}
  <p class="error" role="alert">{error}</p>
{:else if games && games.length === 0}
  <p class="note">
    No backups yet. Addonium makes one before it changes your addons, while backups are on.
  </p>
{:else if games}
  <p class="note">
    Puts a game version’s addon settings back as they were when the backup was taken. Your current
    settings are backed up first.
  </p>
  {#each games as g (g.gameFolder)}
    <h4>{g.label}</h4>
    <ul>
      {#each g.backups as b (b.file)}
        <li>
          <div class="row">
            <span class="when">{dateTime.format(b.takenMs)}</span>
            <span class="size">{sizeText(b.bytes)}</span>
            <button
              disabled={restoring !== null || confirming === key(g, b)}
              onclick={() => (confirming = key(g, b))}
            >
              Restore…
            </button>
          </div>
          {#if confirming === key(g, b)}
            <div
              class="confirm"
              role="alertdialog"
              aria-label={`Restore ${g.label}’s addon settings?`}
            >
              <p>
                <strong>Quit World of Warcraft first.</strong> The game saves your settings when it quits,
                so if it’s running it would overwrite the restored ones.
              </p>
              <p class="note">
                {g.label}’s addon settings go back to {dateTime.format(b.takenMs)}. The ones you
                have now are backed up first, so you can go back.
              </p>
              <div class="actions">
                <button class="primary" disabled={restoring !== null} onclick={() => restore(g, b)}>
                  {restoring === key(g, b) ? 'Restoring…' : 'Restore'}
                </button>
                <button disabled={restoring !== null} onclick={() => (confirming = null)}>
                  Cancel
                </button>
              </div>
            </div>
          {/if}
        </li>
      {/each}
    </ul>
  {/each}
{/if}

<style>
  .note {
    margin: 4px 0 0;
    font-size: 13px;
    color: var(--muted);
  }

  h4 {
    margin: 12px 0 4px;
    font-size: 13px;
    font-weight: 600;
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li + li {
    border-top: 1px solid var(--border);
  }

  .row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 6px 0;
  }

  .when {
    flex: 1;
  }

  .size {
    color: var(--muted);
    font-size: 13px;
    font-variant-numeric: tabular-nums;
  }

  .confirm {
    margin: 0 0 8px;
    padding: 10px 12px;
    border: 1px solid color-mix(in srgb, var(--accent) 45%, transparent);
    border-radius: 8px;
    background: color-mix(in srgb, var(--accent) 9%, transparent);
  }

  .confirm p {
    margin: 0 0 6px;
  }

  .actions {
    display: flex;
    gap: 8px;
    margin-top: 8px;
  }

  button {
    font: inherit;
    padding: 5px 12px;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--fg);
    cursor: pointer;
  }

  button.primary {
    background: var(--accent);
    border-color: var(--accent);
    color: #fff;
  }

  button:disabled {
    opacity: 0.6;
    cursor: default;
  }

  .error {
    color: #c0392b;
    margin: 4px 0 0;
  }
</style>
