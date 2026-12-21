<script lang="ts">
  // Moving an addon's folders to the Trash, after asking.
  import type { InstalledAddon } from '../api'
  import ConfirmBox from './ConfirmBox.svelte'
  import { usePane } from './pane.svelte'

  let { a }: { a: InstalledAddon } = $props()

  const pane = usePane()
</script>

<div class="remove">
  {#if pane.confirmingRemove === a.id}
    <ConfirmBox
      label={`Remove ${pane.displayTitle(a)}?`}
      action={pane.removing === a.id ? 'Moving to the Trash…' : 'Move to Trash'}
      danger
      busy={pane.removing !== null || pane.busyUpdating || pane.checking}
      cancelBusy={pane.removing !== null}
      onConfirm={() => pane.remove(a)}
      onCancel={() => (pane.confirmingRemove = null)}
    >
      Move {pane.displayTitle(a)} to the Trash?
      {a.folders.length === 1 ? 'Its folder goes' : `Its ${String(a.folders.length)} folders go`} to the
      Trash, where Finder’s
      <strong>Put Back</strong> can restore {a.folders.length === 1 ? 'it' : 'them'}. Your addon
      settings stay as they are.
    </ConfirmBox>
  {:else}
    <div class="actions">
      <button
        disabled={pane.removing !== null ||
          pane.busyUpdating ||
          pane.checking ||
          !!pane.updating[a.id]}
        onclick={() => (pane.confirmingRemove = a.id)}
      >
        Remove…
      </button>
    </div>
  {/if}
</div>
