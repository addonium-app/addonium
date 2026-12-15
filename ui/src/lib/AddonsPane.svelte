<script lang="ts">
  import { onMount } from 'svelte'
  import Package from '@lucide/svelte/icons/package'
  import Search from '@lucide/svelte/icons/search'
  import EmptyState from './EmptyState.svelte'
  import GameIcon from './GameIcon.svelte'
  import {
    addonScan,
    launcherGames,
    type AddonScan,
    type GameVersion,
    type GroupReason,
    type InstalledAddon,
  } from './api'

  interface Props {
    /** Selected game version folder; the Launcher sets it when linking here. */
    selected: string | null
  }

  let { selected = $bindable() }: Props = $props()

  let games = $state<GameVersion[] | null>(null)
  let scan = $state<AddonScan | null>(null)
  let error = $state<string | null>(null)
  let query = $state('')

  const reasonText: Record<GroupReason, string> = {
    root: 'Main folder',
    hint: 'Names this addon in its TOC',
    sharedSourceId: 'Same project ID',
    siblingPrefix: 'Same name prefix as its siblings',
    prefixDependency: 'Requires the main folder',
    nameExtension: 'Named after the main folder',
  }

  const selectedGame = $derived(games?.find((g) => g.folder === selected) ?? null)

  const filtered = $derived.by(() => {
    const addons = scan?.addons ?? []
    const q = query.trim().toLowerCase()
    if (!q) return addons
    return addons.filter(
      (a) =>
        a.title.toLowerCase().includes(q) ||
        a.folders.some((f) => f.name.toLowerCase().includes(q)),
    )
  })

  const folderCount = $derived(
    (scan?.addons ?? []).reduce((n, a) => n + a.folders.length, 0) + (scan?.unloadable.length ?? 0),
  )

  onMount(async () => {
    try {
      games = await launcherGames()
      if (!games.some((g) => g.folder === selected)) {
        selected = (games.find((g) => g.state === 'installed') ?? games[0])?.folder ?? null
      }
    } catch (e) {
      error = typeof e === 'string' ? e : 'Discovery failed.'
    }
  })

  // Load the selected game version's addons; ignore responses for an earlier selection.
  $effect(() => {
    const folder = selected
    if (!folder) return
    let current = true
    scan = null
    error = null
    addonScan(folder)
      .then((result) => {
        if (current) scan = result
      })
      .catch((e: unknown) => {
        if (current) error = typeof e === 'string' ? e : "Couldn't read the addons."
      })
    return () => {
      current = false
    }
  })

  function sources(a: InstalledAddon): string[] {
    const list: string[] = []
    if (a.sourceIds.curseforge) list.push('CurseForge')
    if (a.sourceIds.wago) list.push('Wago')
    if (a.sourceIds.wowinterface) list.push('WoWInterface')
    return list
  }

  const plural = (n: number, word: string) => `${String(n)} ${word}${n === 1 ? '' : 's'}`
</script>

{#if games !== null && games.length === 0}
  <div class="pane-body">
    <EmptyState
      icon={Package}
      title="No World of Warcraft found"
      text="Install World of Warcraft through Battle.net, then come back here."
    />
  </div>
{:else}
  <div class="toolbar">
    {#if games}
      <div class="switcher" role="group" aria-label="Game version">
        {#each games as g (g.folder)}
          <button
            class:selected={g.folder === selected}
            aria-pressed={g.folder === selected}
            onclick={() => (selected = g.folder)}
          >
            <GameIcon folder={g.folder} size={20} />
            {g.label}
          </button>
        {/each}
      </div>
    {/if}
    <label class="search">
      <Search size={14} aria-hidden="true" />
      <span class="visually-hidden">Search addons</span>
      <input type="search" placeholder="Search" bind:value={query} />
    </label>
  </div>

  {#if error}
    <p class="error" role="alert">{error}</p>
  {:else if scan === null}
    <p class="muted status">Reading addons…</p>
  {:else if scan.addons.length === 0}
    <div class="pane-body">
      <EmptyState
        icon={Package}
        title="No addons yet"
        text={`${selectedGame?.label ?? 'This game version'} has no addons installed.`}
      />
    </div>
  {:else}
    <p class="muted status">
      {plural(scan.addons.length, 'addon')} · {plural(folderCount, 'folder')}
      {#if query && filtered.length !== scan.addons.length}· {filtered.length} shown{/if}
    </p>
    <ul class="addons">
      {#each filtered as a (a.id)}
        <li>
          <details>
            <summary>
              <span class="title">{a.title}</span>
              {#if a.version}<span class="version">{a.version}</span>{/if}
              <span class="badges">
                {#if a.loadAllowed === false}
                  <span class="badge warn">Not for this game version</span>
                {:else if a.interfaceStatus === 'outOfDate'}
                  <span class="badge warn">Out of date</span>
                {/if}
                {#each sources(a) as s (s)}<span class="badge">{s}</span>{/each}
                {#if a.folders.length > 1}<span class="badge">
                    {plural(a.folders.length, 'folder')}
                  </span>{/if}
              </span>
            </summary>
            <div class="detail">
              {#if a.author}<p><span class="muted">By</span> {a.author}</p>{/if}
              {#if a.notes}<p class="muted">{a.notes}</p>{/if}
              {#if a.ambiguousWith.length}
                <p class="muted">
                  Might belong with {a.ambiguousWith.join(' or ')}; Addonium will know once it's
                  matched to its source.
                </p>
              {/if}
              <table>
                <thead><tr><th>Folder</th><th>Why it's here</th><th>TOC</th></tr></thead>
                <tbody>
                  {#each a.folders as f (f.name)}
                    <tr>
                      <td class="mono">{f.name}</td>
                      <td>{reasonText[f.reason]}</td>
                      <td class="mono">{f.tocFile}</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          </details>
        </li>
      {/each}
    </ul>
    {#if scan.unloadable.length}
      <p class="muted status">
        Not loaded by the game (no matching TOC): {scan.unloadable.join(', ')}
      </p>
    {/if}
  {/if}
{/if}

<style>
  .toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px;
    margin: 24px 0 12px;
  }

  .switcher {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .switcher button {
    display: flex;
    align-items: center;
    gap: 8px;
    font: inherit;
    padding: 5px 12px 5px 6px;
    border-radius: 999px;
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--fg);
    cursor: pointer;
  }

  .switcher button.selected {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 12%, var(--surface));
    color: var(--accent);
    font-weight: 600;
  }

  .search {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--muted);
  }

  .search input {
    border: 0;
    outline: none;
    background: transparent;
    font: inherit;
    color: var(--fg);
    width: 180px;
  }

  .status {
    font-size: 13px;
    margin: 8px 0;
  }

  .addons {
    list-style: none;
    margin: 0;
    padding: 0;
    border-radius: 10px;
    border: 1px solid var(--border);
    background: var(--surface);
  }

  .addons li + li {
    border-top: 1px solid var(--border);
  }

  summary {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 14px;
    cursor: pointer;
  }

  .title {
    font-weight: 600;
  }

  .version {
    color: var(--muted);
    font-size: 13px;
  }

  .badges {
    margin-left: auto;
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .badge {
    font-size: 11px;
    font-weight: 600;
    padding: 2px 8px;
    border-radius: 999px;
    color: var(--muted);
    background: color-mix(in srgb, var(--fg) 7%, transparent);
  }

  .badge.warn {
    color: #b45309;
    background: color-mix(in srgb, #f59e0b 18%, transparent);
  }

  .detail {
    padding: 0 14px 14px 30px;
    font-size: 13px;
  }

  .detail p {
    margin: 0 0 6px;
  }

  table {
    border-collapse: collapse;
    margin-top: 6px;
  }

  th {
    text-align: left;
    font-weight: 600;
    color: var(--muted);
    padding: 4px 16px 4px 0;
  }

  td {
    padding: 3px 16px 3px 0;
  }

  .mono {
    font-family: ui-monospace, monospace;
    font-size: 12px;
  }

  .error {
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
