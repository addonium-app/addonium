<script lang="ts">
  import { onMount } from 'svelte'
  import ChevronRight from '@lucide/svelte/icons/chevron-right'
  import ExternalLink from '@lucide/svelte/icons/external-link'
  import Package from '@lucide/svelte/icons/package'
  import Search from '@lucide/svelte/icons/search'
  import EmptyState from './EmptyState.svelte'
  import GameIcon from './GameIcon.svelte'
  import StatusIcon from './StatusIcon.svelte'
  import {
    addonScan,
    addonsLastChecked,
    preferences,
    setAddonIgnored,
    launcherGames,
    openSourceLink,
    type AddonScan,
    type GameVersion,
    type GroupReason,
    type Source,
  } from './api'
  import { describeCheckedOn } from './updates.svelte'

  interface Props {
    /** Selected game version folder; the Launcher sets it when linking here. */
    selected: string | null
  }

  let { selected = $bindable() }: Props = $props()

  let games = $state<GameVersion[] | null>(null)
  let scan = $state<AddonScan | null>(null)
  /** When this game version's addons were last checked for updates (ms), if ever. */
  let lastChecked = $state<number | null>(null)
  /** Folder-level detail is for troubleshooting; most players don't need it (#118). */
  let showAdvanced = $state(false)
  let ignoreError = $state<string | null>(null)

  const ignoredCount = $derived((scan?.addons ?? []).filter((a) => a.ignored).length)

  onMount(() => {
    preferences()
      .then((p) => {
        showAdvanced = p.showAdvancedAddonInfo
      })
      .catch(() => {
        // Keep the simple view.
      })
  })

  /** When a row opens, scroll just enough to show its details (they may start below the fold). */
  function revealDetails(event: Event) {
    const details = event.currentTarget as HTMLDetailsElement
    if (!details.open) return
    const reduce = window.matchMedia('(prefers-reduced-motion: reduce)').matches
    details.scrollIntoView({ block: 'nearest', behavior: reduce ? 'auto' : 'smooth' })
  }

  async function setIgnored(id: string, ignored: boolean) {
    const folder = selected
    const current = scan
    if (!folder || !current) return
    const addon = current.addons.find((a) => a.id === id)
    if (!addon) return
    addon.ignored = ignored
    ignoreError = null
    try {
      await setAddonIgnored(folder, id, ignored)
    } catch {
      addon.ignored = !ignored
      ignoreError = 'Couldn’t save that change. Try again.'
    }
  }
  let error = $state<string | null>(null)
  let linkError = $state<string | null>(null)
  let query = $state('')

  const reasonText: Record<GroupReason, string> = {
    root: 'Main folder',
    hint: 'Names this addon in its TOC',
    sharedSourceId: 'Same project ID',
    siblingPrefix: 'Same name prefix as its siblings',
    prefixDependency: 'Requires the main folder',
    nameExtension: 'Named after the main folder',
  }

  const sourceName: Record<Source, string> = {
    curseforge: 'CurseForge',
    wago: 'Wago',
    wowinterface: 'WoWInterface',
    github: 'GitHub',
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
    lastChecked = null
    addonsLastChecked(folder)
      .then((at) => {
        if (current) lastChecked = at
      })
      .catch(() => {
        // Unknown: shown as not checked.
      })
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

  const dateFormat = new Intl.DateTimeFormat(undefined, {
    day: 'numeric',
    month: 'short',
    year: 'numeric',
  })
  const date = (ms: number | null) => (ms === null ? '—' : dateFormat.format(new Date(ms)))

  async function open(url: string) {
    try {
      await openSourceLink(url)
      linkError = null
    } catch {
      linkError = "Couldn't open the link."
    }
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
    <p class="muted status-line">Reading addons…</p>
  {:else if scan.addons.length === 0}
    <div class="pane-body">
      <EmptyState
        icon={Package}
        title="No addons yet"
        text={`${selectedGame?.label ?? 'This game version'} has no addons installed.`}
      />
    </div>
  {:else}
    <p class="muted status-line">
      {plural(scan.addons.length, 'addon')}{#if ignoredCount > 0}&nbsp;({ignoredCount} ignored){/if}{#if showAdvanced}
        · {plural(folderCount, 'folder')}{/if}
      {#if query && filtered.length !== scan.addons.length}· {filtered.length} shown{/if}
      <span class="checked">
        {#if lastChecked === null}
          Not checked for updates yet
        {:else}
          Last checked for updates {describeCheckedOn(lastChecked)}
        {/if}
      </span>
    </p>
    {#if linkError}<p class="error" role="alert">{linkError}</p>{/if}
    {#if ignoreError}<p class="error" role="alert">{ignoreError}</p>{/if}
    <div class="list">
      <div class="row head" aria-hidden="true">
        <span></span>
        <span>Addon</span>
        <span>Version</span>
        <span>Updated at source</span>
        <span>Updated locally</span>
        <span>Source</span>
      </div>
      <ul>
        {#each filtered as a (a.id)}
          <li class:ignored={a.ignored}>
            <details ontoggle={revealDetails}>
              <summary class="row">
                <StatusIcon status={a.status} />
                <span class="title">
                  <span class="disclosure" aria-hidden="true"><ChevronRight size={14} /></span>
                  {a.title}
                  {#if a.ignored}<span class="tag">Ignored</span>{/if}
                </span>
                <span class="cell">{a.version ?? '—'}</span>
                <span class="cell">{date(a.updatedAtSourceMs)}</span>
                <span class="cell">{date(a.updatedLocallyMs)}</span>
                <span class="cell">
                  {#if a.managedFrom}<span class="pill">{sourceName[a.managedFrom]}</span>{/if}
                </span>
              </summary>
              <div class="detail">
                {#if a.author}<p><span class="muted">By</span> {a.author}</p>{/if}
                {#if a.notes}<p class="muted">{a.notes}</p>{/if}
                {#if a.links.length || a.sourceIds.curseforge}
                  <div class="links">
                    {#each a.links as link (link.url)}
                      <button onclick={() => open(link.url)}>
                        Open on {sourceName[link.source]}
                        <ExternalLink size={13} aria-hidden="true" />
                      </button>
                    {/each}
                    {#if a.sourceIds.curseforge}
                      <span class="muted hint">
                        The CurseForge link appears once Addonium matches this addon.
                      </span>
                    {/if}
                  </div>
                {/if}
                {#if a.ambiguousWith.length}
                  <p class="muted">
                    Might belong with {a.ambiguousWith.join(' or ')}; Addonium will know once it's
                    matched to its source.
                  </p>
                {/if}
                <label class="ignore">
                  <input
                    type="checkbox"
                    checked={a.ignored}
                    onchange={(e) => setIgnored(a.id, e.currentTarget.checked)}
                  />
                  Ignore this addon
                </label>
                <p class="muted hint">
                  {#if a.status === 'notForThisVersion'}
                    It isn’t made for this game version, so it’s ignored unless you change this.
                  {:else}
                    Addonium won’t check or update it. Useful if another program manages it.
                  {/if}
                </p>
                {#if showAdvanced}
                  <table>
                    <caption class="muted">{plural(a.folders.length, 'folder')}</caption>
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
                {/if}
              </div>
            </details>
          </li>
        {/each}
      </ul>
    </div>
    {#if scan.unloadable.length}
      <p class="muted status-line">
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

  .status-line {
    display: flex;
    gap: 4px;
    font-size: 13px;
    margin: 8px 0;
  }

  .status-line .checked {
    margin-left: auto;
  }

  /* The list scrolls inside the pane, its column header staying in view; the game tabs and
     the line above stay put (#119). */
  .list {
    flex: 1 1 auto;
    min-height: 120px;
    border-radius: 10px;
    border: 1px solid var(--border);
    background: var(--surface);
    overflow: auto;
  }

  .list ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .list li {
    border-top: 1px solid var(--border);
  }

  /* The sticky header draws the line above the first row. */
  .list li:first-child {
    border-top: 0;
  }

  .row {
    display: grid;
    grid-template-columns: 22px minmax(0, 1fr) 110px 130px 130px 110px;
    align-items: center;
    gap: 12px;
    padding: 10px 14px;
  }

  .row.head {
    position: sticky;
    top: 0;
    z-index: 1;
    background: var(--surface);
    border-bottom: 1px solid var(--border);
    padding-block: 8px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--muted);
  }

  summary.row {
    cursor: pointer;
    list-style: none;
  }

  summary.row::-webkit-details-marker {
    display: none;
  }

  /* A chevron before the name turns down when the row is open; the open row is tinted. */
  .disclosure {
    display: inline-flex;
    vertical-align: -2px;
    margin-right: 4px;
    color: var(--muted);
    transition: transform 120ms ease-out;
  }

  details[open] .disclosure {
    transform: rotate(90deg);
  }

  details[open] > summary {
    background: color-mix(in srgb, var(--accent) 7%, transparent);
  }

  @media (prefers-reduced-motion: reduce) {
    .disclosure {
      transition: none;
    }
  }

  /* Ignored addons stay listed, dimmed (#117). */
  li.ignored summary {
    opacity: 0.55;
  }

  .tag {
    margin-left: 6px;
    padding: 1px 6px;
    border-radius: 6px;
    font-size: 11px;
    font-weight: 500;
    background: color-mix(in srgb, var(--fg) 10%, transparent);
    color: var(--muted);
  }

  .ignore {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 10px;
    font-weight: 500;
  }

  .detail > .hint {
    margin: 2px 0 8px;
    font-size: 12px;
  }

  .title {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .cell {
    color: var(--muted);
    font-size: 13px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .pill {
    font-size: 11px;
    font-weight: 600;
    padding: 2px 8px;
    border-radius: 999px;
    color: var(--accent);
    background: color-mix(in srgb, var(--accent) 14%, transparent);
  }

  .detail {
    padding: 0 14px 16px 48px;
    font-size: 13px;
  }

  .detail p {
    margin: 0 0 8px;
  }

  .links {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin: 4px 0 12px;
  }

  .links button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font: inherit;
    padding: 5px 12px;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--fg);
    cursor: pointer;
  }

  .links .hint {
    font-size: 12px;
  }

  table {
    border-collapse: collapse;
  }

  caption {
    text-align: left;
    font-size: 12px;
    padding-bottom: 4px;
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
