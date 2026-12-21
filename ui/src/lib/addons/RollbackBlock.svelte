<script lang="ts">
  // Rolling an addon back to the release Addonium installed before, after asking.
  import type { AddonReview, InstalledAddon, InstalledRelease } from '../api'
  import ConfirmBox from './ConfirmBox.svelte'
  import { rollbackKey, usePane } from './pane.svelte'
  import { listed, progressText, sourceName } from './text'

  let {
    a,
    r,
    target,
    back,
  }: {
    a: InstalledAddon
    r: AddonReview | undefined
    target: InstalledRelease
    /** The earlier version. */
    back: string
  } = $props()

  const pane = usePane()
  const gone = $derived(pane.rollbackGone[rollbackKey(target)])
  const busy = $derived(pane.busyUpdating || pane.checking || pane.removing !== null)
</script>

<div class="rollback">
  {#if pane.rollbackDrop[a.id]}
    {@const dropped = pane.rollbackDrop[a.id] ?? []}
    {@const them = dropped.length === 1 ? 'it' : 'them'}
    <ConfirmBox
      label="Remove folders the earlier release doesn’t have?"
      action="Roll back and move to Trash"
      warn
      {busy}
      onConfirm={() => pane.rollBack(a, target, true)}
      onCancel={() => {
        pane.rollbackDrop = Object.fromEntries(
          Object.entries(pane.rollbackDrop).filter(([k]) => k !== a.id),
        )
      }}
    >
      {back} doesn’t include {listed(dropped)}. Rolling back moves {them} to the Trash, where Finder’s
      <strong>Put Back</strong> can restore {them}. Your addon settings stay as they are.
    </ConfirmBox>
  {:else if pane.confirmingRollback === a.id}
    <ConfirmBox
      label={`Roll back to ${back}?`}
      action="Roll back"
      {busy}
      onConfirm={() => pane.rollBack(a, target)}
      onCancel={() => (pane.confirmingRollback = null)}
    >
      Roll back to {back}? Addonium downloads it again from {sourceName[target.source]} and replaces the
      files of {target.version}{r?.local.kind === 'modifiedLocally'
        ? ', including the ones you changed'
        : ''}. Your addon settings stay as they are.
    </ConfirmBox>
  {:else}
    <div class="actions">
      <button
        disabled={busy || !!pane.updating[a.id] || gone !== undefined}
        onclick={() => (pane.confirmingRollback = a.id)}
      >
        {pane.updating[a.id] ? progressText(pane.updating[a.id]) : `Roll back to ${back}`}
      </button>
    </div>
    {#if gone}
      <p class="muted hint">
        {sourceName[target.source]} no longer offers {back}, so Addonium can’t roll back to it.
      </p>
    {/if}
  {/if}
</div>
