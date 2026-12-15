<script lang="ts">
  import { onMount } from 'svelte'
  import Gamepad2 from '@lucide/svelte/icons/gamepad-2'
  import EmptyState from './EmptyState.svelte'
  import { discoverInstalls, type GameVersion, type InstallState, type WowInstall } from './api'

  let installs = $state<WowInstall[] | null>(null)
  let error = $state<string | null>(null)

  const stateText: Record<InstallState, string> = {
    installed: 'Installed',
    inactive: 'Not active in Battle.net',
    leftover: 'Not installed · addons only',
  }

  /** "1.15.9.71313" → "1.15.9 (build 71313)" */
  function formatVersion(v: string | null): string | null {
    if (!v) return null
    const parts = v.split('.')
    if (parts.length < 4) return v
    return `${parts.slice(0, -1).join('.')} (build ${String(parts.at(-1))})`
  }

  function addonText(g: GameVersion): string {
    if (!g.addonsDir) return 'No AddOns folder'
    return g.addonFolders === 1 ? '1 addon folder' : `${String(g.addonFolders)} addon folders`
  }

  onMount(async () => {
    try {
      installs = await discoverInstalls()
    } catch (e) {
      error = typeof e === 'string' ? e : 'Discovery failed.'
    }
  })
</script>

{#if error}
  <p class="error" role="alert">Couldn't read your World of Warcraft folder: {error}</p>
{:else if installs === null}
  <p class="muted">Looking for World of Warcraft…</p>
{:else if installs.length === 0}
  <div class="pane-body">
    <EmptyState
      icon={Gamepad2}
      title="No World of Warcraft found"
      text="Addonium looked in /Applications/World of Warcraft. Adding other locations comes in a later update."
    />
  </div>
{:else}
  {#each installs as install (install.root)}
    <p class="root">{install.root}</p>
    <div class="cards">
      {#each install.gameVersions as g (g.folder)}
        <article class="card" class:dim={g.state !== 'installed'}>
          <header>
            <h2>{g.label}</h2>
            <span class="badge {g.state}">{stateText[g.state]}</span>
          </header>
          <dl>
            {#if formatVersion(g.version)}
              <dt>Version</dt>
              <dd>{formatVersion(g.version)}</dd>
            {/if}
            <dt>Addons</dt>
            <dd>{addonText(g)}</dd>
            <dt>Folder</dt>
            <dd class="mono">{g.folder}</dd>
          </dl>
        </article>
      {/each}
    </div>
  {/each}
  <p class="muted note">Launching through Battle.net arrives in a later milestone.</p>
{/if}

<style>
  .root {
    margin: 24px 0 12px;
    color: var(--muted);
    font-size: 12px;
  }

  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(240px, 1fr));
    gap: 14px;
  }

  .card {
    padding: 16px;
    border-radius: 12px;
    background: var(--surface);
    border: 1px solid var(--border);
  }

  .card.dim {
    opacity: 0.72;
  }

  .card header {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-bottom: 12px;
  }

  h2 {
    margin: 0;
    font-size: 16px;
  }

  .badge {
    align-self: flex-start;
    font-size: 11px;
    font-weight: 600;
    padding: 2px 8px;
    border-radius: 999px;
    color: var(--muted);
    background: color-mix(in srgb, var(--fg) 8%, transparent);
  }

  .badge.installed {
    color: var(--accent);
    background: color-mix(in srgb, var(--accent) 14%, transparent);
  }

  dl {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 4px 12px;
    margin: 0;
    font-size: 13px;
  }

  dt {
    color: var(--muted);
  }

  dd {
    margin: 0;
  }

  .mono {
    font-family: ui-monospace, monospace;
    font-size: 12px;
  }

  .note {
    margin-top: 20px;
    font-size: 12px;
  }

  .error {
    margin-top: 24px;
    color: #c0392b;
  }
</style>
