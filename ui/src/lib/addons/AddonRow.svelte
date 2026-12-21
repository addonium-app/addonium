<script lang="ts">
  // One addon in the list: its summary row, opening to its details.
  import ChevronRight from '@lucide/svelte/icons/chevron-right'
  import LoaderCircle from '@lucide/svelte/icons/loader-circle'
  import type { InstalledAddon } from '../api'
  import StatusIcon from '../StatusIcon.svelte'
  import AddonDetails from './AddonDetails.svelte'
  import { usePane } from './pane.svelte'
  import { rowStatus } from './review'
  import { date, progressText, sourceName } from './text'

  let { a }: { a: InstalledAddon } = $props()

  const pane = usePane()
  const r = $derived(pane.reviews[a.id])

  /** When a row opens, scroll just enough to show its details (they may start below the fold). */
  function revealDetails(event: Event) {
    const details = event.currentTarget as HTMLDetailsElement
    if (!details.open) return
    const reduce = window.matchMedia('(prefers-reduced-motion: reduce)').matches
    details.scrollIntoView({ block: 'nearest', behavior: reduce ? 'auto' : 'smooth' })
  }
</script>

<li class:ignored={a.ignored}>
  <details ontoggle={revealDetails} data-addon={a.id}>
    <summary class="row">
      {#if pane.checking && pane.waiting[a.id]}
        <span class="spin row-spin" title="Checking…">
          <LoaderCircle size={18} aria-label="Checking" />
        </span>
      {:else if pane.updating[a.id]}
        <span class="spin row-spin" title={progressText(pane.updating[a.id])}>
          <LoaderCircle size={18} aria-label="Updating" />
        </span>
      {:else}
        <StatusIcon status={rowStatus(a, r)} />
      {/if}
      <span class="title">
        <span class="disclosure" aria-hidden="true"><ChevronRight size={14} /></span>
        <span class="name">{pane.displayTitle(a)}</span>
        {#if a.ignored}<span class="tag">Ignored</span>{/if}
        {#if !a.ignored && a.pinned}
          <span class="tag" title="Pinned: Addonium keeps this version">Pinned</span>
        {/if}
        {#if !a.ignored && r?.local.kind === 'modifiedLocally'}
          <span class="tag warn">Modified locally</span>
        {/if}
        {#if !a.ignored && a.missingDependencies.length}
          <span class="tag warn">Missing dependency</span>
        {/if}
        {#if pane.updating[a.id]}
          <span class="tag" aria-live="polite">{progressText(pane.updating[a.id])}</span>
        {/if}
      </span>
      <span class="cell">{a.version ?? '—'}</span>
      <span class="cell">
        {date(r?.update?.latest?.releasedMs ?? a.updatedAtSourceMs)}
      </span>
      <span class="cell">{date(a.updatedLocallyMs)}</span>
      <span class="cell">
        {#if r?.confirmed}
          <span class="pill">{sourceName[r.confirmed.source]}</span>
        {:else if !a.ignored && r?.preselected}
          <span class="pill pending" title="Found here, not confirmed yet">
            {sourceName[r.preselected]}?
          </span>
        {:else if a.managedFrom}
          <span class="pill">{sourceName[a.managedFrom]}</span>
        {/if}
      </span>
    </summary>
    <AddonDetails {a} {r} />
  </details>
</li>
