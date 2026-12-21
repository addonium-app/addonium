<script lang="ts">
  import { onMount } from 'svelte'
  import FolderPlus from '@lucide/svelte/icons/folder-plus'
  import GameIcon from './GameIcon.svelte'
  import {
    addInstall,
    chooseInstallFolder,
    discoverInstalls,
    extraInstalls,
    removeInstall,
    type WowInstall,
  } from './api'
  import { toast } from './toast.svelte'

  interface Props {
    /** Called with the installs whenever they change. */
    onchange?: (installs: WowInstall[]) => void
  }

  let { onchange }: Props = $props()

  let installs = $state<WowInstall[] | null>(null)
  let added = $state<string[]>([])
  let error = $state<string | null>(null)
  let busy = $state(false)

  function update(next: WowInstall[]) {
    installs = next
    onchange?.(next)
  }

  onMount(async () => {
    try {
      update(await discoverInstalls())
      added = await extraInstalls()
    } catch (e) {
      error = typeof e === 'string' ? e : 'Couldn’t look for your games.'
      update([])
    }
  })

  async function add() {
    error = null
    try {
      const folder = await chooseInstallFolder()
      if (!folder) return
      busy = true
      update(await addInstall(folder))
      added = await extraInstalls()
      toast('Game install added.')
    } catch (e) {
      error = typeof e === 'string' ? e : 'Couldn’t add that folder.'
    } finally {
      busy = false
    }
  }

  async function forget(root: string) {
    error = null
    busy = true
    try {
      update(await removeInstall(root))
      added = await extraInstalls()
    } catch (e) {
      error = typeof e === 'string' ? e : 'Couldn’t remove that install.'
    } finally {
      busy = false
    }
  }

  function shortPath(path: string): string {
    return path.replace(/^\/Users\/[^/]+/, '~')
  }

  const stateText: Record<string, string> = {
    installed: '',
    inactive: 'Not active in Battle.net',
    leftover: 'Game not installed (leftover folder)',
  }
</script>

{#if installs === null}
  <p class="muted">Looking for your games…</p>
{:else}
  {#if installs.length === 0}
    <p class="lead">
      No World of Warcraft install was found in the usual place (<code>
        /Applications/World of Warcraft
      </code>). If it’s somewhere else, add it below.
    </p>
  {/if}
  <div class="installs">
    {#each installs as install (install.root)}
      <section class="install">
        <header>
          <span class="path" title={install.root}>{shortPath(install.root)}</span>
          {#if added.includes(install.root)}
            <button class="small" disabled={busy} onclick={() => forget(install.root)}>
              Remove
            </button>
          {/if}
        </header>
        <ul>
          {#each install.gameVersions as g (g.folder)}
            <li class:dim={g.state !== 'installed'}>
              <GameIcon folder={g.folder} size={28} />
              <span class="name">{g.label}</span>
              <span class="detail">
                {#if g.version}{g.version}{/if}
                {#if g.addonFolders > 0}· {g.addonFolders} addon folders{/if}
                {#if stateText[g.state]}· {stateText[g.state]}{/if}
              </span>
            </li>
          {/each}
          {#each install.ignoredVersions as g (g.folder)}
            <li class="dim">
              <GameIcon folder={g.folder} size={28} />
              <span class="name">{g.label}</span>
              <span class="detail">
                · Ignored: Addonium already manages {g.label} from
                <span title={g.managedIn}>{shortPath(g.managedIn)}</span>, and can’t yet manage two
                installs with the same game version.
              </span>
            </li>
          {/each}
        </ul>
      </section>
    {/each}
  </div>
  <div class="actions">
    <button onclick={add} disabled={busy}>
      <FolderPlus size={15} aria-hidden="true" /> Add another install…
    </button>
    <span class="hint">
      For a World of Warcraft folder outside Applications, or on another drive.
    </span>
  </div>
{/if}

{#if error}<p class="error" role="alert">{error}</p>{/if}

<style>
  .installs {
    display: grid;
    gap: 12px;
    max-width: 780px;
  }

  .install {
    border-radius: 10px;
    border: 1px solid var(--border);
    background: var(--surface);
    overflow: hidden;
  }

  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 8px 14px;
    border-bottom: 1px solid var(--border);
    font-size: 13px;
    color: var(--muted);
  }

  .path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  li {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 14px;
  }

  li + li {
    border-top: 1px solid var(--border);
  }

  li.dim {
    opacity: 0.6;
  }

  .name {
    font-weight: 600;
  }

  .detail {
    color: var(--muted);
    font-size: 13px;
  }

  .actions {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-top: 14px;
  }

  .hint,
  .muted {
    color: var(--muted);
    font-size: 13px;
  }

  .lead {
    margin: 0 0 12px;
  }

  button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font: inherit;
    padding: 6px 14px;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--fg);
    cursor: pointer;
  }

  button.small {
    padding: 2px 10px;
    font-size: 12px;
  }

  button:disabled {
    opacity: 0.6;
    cursor: default;
  }

  .error {
    color: #c0392b;
    margin-top: 10px;
  }
</style>
