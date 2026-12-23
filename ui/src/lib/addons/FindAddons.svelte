<script lang="ts">
  // "Find more": search the enabled sources for addons to install in this game version (#253).
  import LoaderCircle from '@lucide/svelte/icons/loader-circle'
  import Package from '@lucide/svelte/icons/package'
  import Search from '@lucide/svelte/icons/search'
  import {
    addonLogo,
    installAddon,
    searchAddons,
    type FoundAddon,
    type FoundOffer,
    type SearchFailure,
    type Source,
    type UpdateProgress,
  } from '../api'
  import { toast } from '../toast.svelte'
  import { usePane } from './pane.svelte'
  import { date, listed, plural, progressText, sourceName } from './text'

  const pane = usePane()

  let text = $state('')
  /** The last search's text, once it finished; null before any search. */
  let searched = $state<string | null>(null)
  let searching = $state(false)
  let found = $state<FoundAddon[]>([])
  let failures = $state<SearchFailure[]>([])
  let error = $state<string | null>(null)
  /** The source picked for each result (by its first offer), when not the preselected one. */
  let picked = $state<Record<string, Source>>({})
  /** The result being installed, and how far it got. */
  let installing = $state<{ key: string; progress: UpdateProgress | { kind: 'queued' } } | null>(
    null,
  )
  /** Logos by `source:projectId`: a data: URL, or null when there's none to show. */
  let logos = $state<Record<string, string | null>>({})

  const offerKey = (o: FoundOffer) => `${o.source}:${o.projectId}`
  const resultKey = (f: FoundAddon) => (f.offers[0] ? offerKey(f.offers[0]) : f.name)

  /** The offer Install uses: the user's pick, else the preselected one. */
  function chosen(f: FoundAddon): FoundOffer | undefined {
    const source = picked[resultKey(f)] ?? f.preselected
    return f.offers.find((o) => o.source === source && !o.withheld)
  }

  const deliverable = (f: FoundAddon) => f.offers.filter((o) => !o.withheld)

  const compact = new Intl.NumberFormat(undefined, { notation: 'compact' })

  /** The game version the results are for. */
  let resultsFor: string | null = null

  // A new game version starts a new search.
  $effect(() => {
    const folder = pane.selected
    if (folder === resultsFor) return
    resultsFor = folder
    found = []
    failures = []
    searched = null
    error = null
    picked = {}
  })

  async function search(event: SubmitEvent) {
    event.preventDefault()
    const folder = pane.selected
    const query = text.trim()
    if (!folder || !query || searching) return
    searching = true
    error = null
    try {
      const results = await searchAddons(folder, query)
      if (pane.selected !== folder) return
      found = results.found
      failures = results.failures
      searched = query
      picked = {}
      for (const f of found) void loadLogo(folder, f)
    } catch (e) {
      error = typeof e === 'string' ? e : 'Couldn’t search. Try again.'
    } finally {
      searching = false
    }
  }

  /** The logo of a result's first offer that has one; fetched once per session by the app. */
  async function loadLogo(folder: string, f: FoundAddon) {
    const offer = f.offers.find((o) => o.hasLogo)
    if (!offer) return
    const key = offerKey(offer)
    if (key in logos) return
    try {
      const logo = await addonLogo(folder, offer.source, offer.projectId)
      logos[key] = logo
    } catch {
      logos[key] = null
    }
  }

  function logoOf(f: FoundAddon): string | null {
    const offer = f.offers.find((o) => o.hasLogo)
    return offer ? (logos[offerKey(offer)] ?? null) : null
  }

  async function install(f: FoundAddon) {
    const folder = pane.selected
    const offer = chosen(f)
    if (!folder || !offer || installing || pane.busyUpdating || pane.checking) return
    const key = resultKey(f)
    installing = { key, progress: { kind: 'queued' } }
    try {
      const done = await installAddon(folder, offer.source, offer.projectId, (p) => {
        if (installing?.key === key) installing = { key, progress: p }
      })
      f.installed = done.addon
      toast(`Installed ${f.name} ${done.version} from ${sourceName[offer.source]}.`)
      if (done.missingDependencies.length > 0) {
        const missing = done.missingDependencies
        toast(
          `${f.name} also needs ${listed(missing)}, which ${
            missing.length === 1 ? 'isn’t' : 'aren’t'
          } installed.`,
          'error',
        )
      }
      if (pane.selected === folder) await pane.refresh()
    } catch (e) {
      toast(
        `Couldn’t install ${f.name}: ${typeof e === 'string' ? e : 'something went wrong'}.`,
        'error',
      )
    } finally {
      installing = null
    }
  }

  const usableNames = $derived(
    pane.sourceStates
      // GitHub and GitLab have no search (ADR-0012).
      .filter((s) => s.source !== 'github' && s.source !== 'gitlab' && pane.usable(s.source))
      .map((s) => sourceName[s.source]),
  )
</script>

<form class="find-form" role="search" onsubmit={search}>
  <label class="search find-search">
    <Search size={14} aria-hidden="true" />
    <span class="visually-hidden">Search for addons to install</span>
    <input type="search" placeholder="Addon name" bind:value={text} maxlength="100" />
  </label>
  <button class="primary find-go" disabled={searching || !text.trim()}>
    {#if searching}
      <span class="spin" aria-hidden="true"><LoaderCircle size={14} /></span>
      Searching…
    {:else}
      Search
    {/if}
  </button>
</form>

{#if error}
  <p class="error" role="alert">{error}</p>
{/if}
{#each failures as f (f.source)}
  <p class="muted status-line">
    Couldn’t reach {sourceName[f.source]}, so its results are missing.
  </p>
{/each}

{#if searched === null}
  <p class="muted status-line">
    {#if usableNames.length}
      Search {listed(usableNames)} for addons to install in {pane.selectedGame?.label ??
        'this game version'}.
    {:else}
      Turn on a source in Settings → Sources to search for addons.
    {/if}
  </p>
{:else if found.length === 0}
  <p class="muted status-line">Nothing found for “{searched}”.</p>
{:else}
  <p class="muted status-line" aria-live="polite">
    {plural(found.length, 'result')} for “{searched}”
  </p>
  <ul class="results">
    {#each found as f (resultKey(f))}
      {@const offer = chosen(f)}
      {@const logo = logoOf(f)}
      {@const key = resultKey(f)}
      <li class="result">
        <div class="logo" aria-hidden="true">
          {#if logo}
            <img src={logo} alt="" width="40" height="40" />
          {:else}
            <Package size={22} />
          {/if}
        </div>
        <div class="about">
          <p class="result-name">
            <strong>{f.name}</strong>
            {#if f.authors.length}<span class="muted">by {f.authors.join(', ')}</span>{/if}
          </p>
          {#if f.summary}<p class="muted result-summary">{f.summary}</p>{/if}
          <p class="muted result-meta">
            {#each f.offers as o (offerKey(o))}
              <span
                class="pill"
                class:pending={o.withheld}
                title={o.withheld ? 'Downloads withheld' : undefined}
              >
                {sourceName[o.source]}
              </span>
            {/each}
            {#if offer?.downloads != null}
              · {compact.format(offer.downloads)} downloads on {sourceName[offer.source]}
            {/if}
            {#if offer?.updatedMs != null}· updated {date(offer.updatedMs)}{/if}
          </p>
          {#if !offer && !f.installed}
            <p class="hint warn">
              Its author doesn’t let other apps download it from {listed(
                f.offers.map((o) => sourceName[o.source]),
              )}, so Addonium can’t install it.
            </p>
          {/if}
        </div>
        <div class="result-actions">
          {#if f.installed}
            <button
              onclick={() => {
                if (f.installed) void pane.showInstalled(f.installed)
              }}
            >
              Installed · Show
            </button>
          {:else if offer}
            {#if deliverable(f).length > 1}
              <label>
                <span class="visually-hidden">Install from</span>
                <select
                  value={offer.source}
                  disabled={installing !== null}
                  onchange={(e) => (picked[key] = e.currentTarget.value as Source)}
                >
                  {#each deliverable(f) as o (offerKey(o))}
                    <option value={o.source}>{sourceName[o.source]}</option>
                  {/each}
                </select>
              </label>
            {/if}
            <button
              class="primary"
              disabled={installing !== null || pane.busyUpdating || pane.checking}
              onclick={() => install(f)}
              aria-live="polite"
            >
              {installing?.key === key
                ? progressText(installing.progress) || 'Installing…'
                : 'Install'}
            </button>
          {/if}
        </div>
      </li>
    {/each}
  </ul>
{/if}
