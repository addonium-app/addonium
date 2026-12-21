<script lang="ts">
  // The Addons pane: one game version's addons. Its state and actions live in
  // `addons/pane.svelte.ts`, shared with the components in `addons/` through context.
  import { onMount } from 'svelte'
  import LoaderCircle from '@lucide/svelte/icons/loader-circle'
  import Package from '@lucide/svelte/icons/package'
  import RefreshCw from '@lucide/svelte/icons/refresh-cw'
  import EmptyState from './EmptyState.svelte'
  import AddonRow from './addons/AddonRow.svelte'
  import AddonsToolbar from './addons/AddonsToolbar.svelte'
  import ConfirmBanner from './addons/ConfirmBanner.svelte'
  import FindAddons from './addons/FindAddons.svelte'
  import { AddonsPaneState, providePane } from './addons/pane.svelte'
  import { plural } from './addons/text'
  import './addons/addons.css'
  import { describeCheckedOn } from './updates.svelte'

  interface Props {
    /** Selected game version folder; the Launcher sets it when linking here. */
    selected: string | null
    /** Opens Settings on the Sources tab. */
    onOpenSources?: () => void
  }

  let { selected = $bindable(), onOpenSources }: Props = $props()

  const pane = providePane(
    new AddonsPaneState({
      selected: () => selected,
      select: (folder) => (selected = folder),
      openSources: () => onOpenSources,
    }),
  )

  onMount(() => {
    pane.loadSettings()
    void pane.loadGames()
  })

  // Load the selected game version's addons; ignore responses for an earlier selection.
  $effect(() => {
    const folder = selected
    if (!folder) return
    return pane.load(folder)
  })

  // The startup check, once its conditions hold (#235, #254).
  $effect(() => {
    pane.maybeCheckOnStart()
  })
</script>

<div class="addons-pane">
  {#if pane.games !== null && pane.games.length === 0}
    <div class="pane-body">
      <EmptyState
        icon={Package}
        title="No World of Warcraft found"
        text="Install World of Warcraft through Battle.net, then come back here."
      />
    </div>
  {:else}
    <AddonsToolbar />

    {#if pane.view === 'find'}
      <FindAddons />
    {:else if pane.error}
      <p class="error" role="alert">{pane.error}</p>
    {:else if pane.scan === null}
      <p class="muted status-line">Reading addons…</p>
    {:else if pane.scan.addons.length === 0}
      <div class="pane-body">
        <EmptyState
          icon={Package}
          title="No addons yet"
          text={`${pane.selectedGame?.label ?? 'This game version'} has no addons installed.`}
        />
      </div>
    {:else}
      {@const scan = pane.scan}
      <p class="muted status-line">
        {plural(scan.addons.length, 'addon')}{#if pane.ignoredCount > 0}&nbsp;({pane.ignoredCount}
          ignored){/if}{#if pane.showAdvanced}
          · {plural(pane.folderCount, 'folder')}{/if}
        {#if pane.query && pane.filtered.length !== scan.addons.length}· {pane.filtered.length} shown{/if}
        {#if pane.updateCount > 0}
          · {plural(pane.updateCount, 'update')} available
        {/if}
        {#if pane.updatable.length > 0 || pane.busyUpdating}
          <button
            class="primary update-all"
            disabled={pane.busyUpdating || pane.checking || pane.allVersions !== null}
            onclick={() => pane.runUpdates(pane.updatable.map((a) => a.id))}
          >
            {#if pane.busyUpdating}
              Updating…
            {:else}
              Update {pane.updatable.length === 1
                ? '1 addon'
                : `all ${String(pane.updatable.length)}`}
            {/if}
          </button>
        {/if}
        <button
          class="check"
          disabled={pane.checking || pane.busyUpdating || pane.allVersions !== null}
          onclick={() => pane.check()}
          aria-live="polite"
        >
          {#if pane.checking}
            Checking for updates…
            <span class="spin" aria-hidden="true"><LoaderCircle size={14} /></span>
          {:else}
            {#if pane.lastChecked === null}
              Not checked for updates yet
            {:else}
              Last checked for updates {describeCheckedOn(pane.lastChecked)}
            {/if}
            <RefreshCw size={14} aria-hidden="true" />
          {/if}
        </button>
      </p>
      <ConfirmBanner />
      {#if pane.linkError}<p class="error" role="alert">{pane.linkError}</p>{/if}
      {#if pane.ignoreError}<p class="error" role="alert">{pane.ignoreError}</p>{/if}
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
          {#each pane.filtered as a (a.id)}
            <AddonRow {a} />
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
</div>
