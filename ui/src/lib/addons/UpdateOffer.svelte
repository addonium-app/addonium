<script lang="ts">
  // Under "Where it comes from": the latest release, and updating to it, asking first when the
  // update would replace changed files or remove folders.
  import type { AddonReview, InstalledAddon } from '../api'
  import ConfirmBox from './ConfirmBox.svelte'
  import { usePane } from './pane.svelte'
  import { canUpdate, replaceable } from './review'
  import { channelName, date, listed, progressText, sourceName } from './text'

  let { a, r }: { a: InstalledAddon; r: AddonReview | undefined } = $props()

  const pane = usePane()
</script>

{#if r?.update}
  {@const u = r.update}
  {@const when = u.latest?.releasedMs != null ? ` (${date(u.latest.releasedMs)})` : ''}
  <p class="hint">
    {#if !u.latest}
      {sourceName[u.source]} has no release for this game version on this addon’s channel.
    {:else if u.status === 'upToDate'}
      Up to date with the latest {channelName[u.latest.channel]}release,
      <strong>{u.latest.version}</strong>{when}.
    {:else if u.status === 'updateAvailable'}
      <span class="update">Update available:</span>
      <strong>{u.latest.version}</strong>{when}.
    {:else}
      Latest {channelName[u.latest.channel]}release:
      <strong>{u.latest.version}</strong>{when}. Addonium can’t tell whether you have it.
    {/if}
    {#if u.latest?.withheld}
      Its author doesn’t let other apps download it from {sourceName[u.source]}.
    {/if}
  </p>
{:else if r?.confirmed && r.proposals.length}
  <p class="muted hint">Check again to see its latest release.</p>
{/if}
{#if canUpdate(a, r) && r?.update?.latest}
  {@const latest = r.update.latest.version}
  {@const busy = pane.busyUpdating || pane.checking}
  {#if pane.confirmingDrop[a.id]}
    {@const gone = pane.confirmingDrop[a.id] ?? []}
    <ConfirmBox
      class="overwrite"
      label="Remove folders the new release doesn’t have?"
      action="Update and move to Trash"
      warn
      {busy}
      onConfirm={() =>
        pane.runUpdates([a.id], r.local.kind === 'modifiedLocally' ? [a.id] : [], [a.id])}
      onCancel={() => {
        pane.confirmingDrop = Object.fromEntries(
          Object.entries(pane.confirmingDrop).filter(([k]) => k !== a.id),
        )
      }}
    >
      {latest} no longer includes {listed(gone)}. Updating moves {gone.length === 1 ? 'it' : 'them'}
      to the Trash, where Finder’s <strong>Put Back</strong> can restore {gone.length === 1
        ? 'it'
        : 'them'}. Your addon settings stay as they are.
    </ConfirmBox>
  {:else if pane.confirmingOverwrite === a.id}
    <ConfirmBox
      class="overwrite"
      label="Replace local changes?"
      action={replaceable(r) ? 'Replace' : 'Replace and update'}
      warn
      {busy}
      onConfirm={() => pane.runUpdates([a.id], [a.id])}
      onCancel={() => (pane.confirmingOverwrite = null)}
    >
      {replaceable(r) ? 'Replacing' : 'Updating'} puts
      {latest} in place of the files you changed. Your addon settings stay as they are.
    </ConfirmBox>
  {:else}
    <div class="actions">
      <button
        class="primary"
        disabled={busy}
        onclick={() => {
          pane.updateOne(a)
        }}
      >
        {pane.updating[a.id]
          ? progressText(pane.updating[a.id])
          : replaceable(r)
            ? `Replace with ${latest}…`
            : `Update to ${latest}`}
      </button>
    </div>
  {/if}
{/if}
{#if r?.local.kind === 'modifiedLocally'}
  <p class="hint warn">
    These files don’t match any release on your sources: they were edited, or come from somewhere
    else. Addonium won’t replace them without asking you.
  </p>
{/if}
