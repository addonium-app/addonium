<script lang="ts">
  // Above the list: addons whose source is waiting for the user, and "Confirm all".
  import CircleHelp from '@lucide/svelte/icons/circle-help'
  import { usePane } from './pane.svelte'
  import { plural } from './text'

  const pane = usePane()
</script>

{#if pane.toConfirm > 0 || pane.toReview > 0}
  {@const toConfirm = pane.toConfirm}
  {@const toReview = pane.toReview}
  <div class="confirm-banner" role="status">
    <CircleHelp size={18} aria-hidden="true" />
    <div class="banner-text">
      <strong>
        {#if toConfirm > 0}
          Addonium found where {plural(toConfirm, 'addon')}
          {toConfirm === 1 ? 'comes' : 'come'} from.
        {:else}
          Some addons need you to choose where they come from.
        {/if}
      </strong>
      <span>
        Confirm sources so Addonium can tell you about updates.
        {#if pane.waitingForYou.length > 0 && pane.waitingForYou.length <= 3}
          Waiting for you:
          {#each pane.waitingForYou as a, i (a.id)}
            <button
              class="link"
              onclick={() => {
                pane.openAddon(a.id)
              }}
            >
              {pane.displayTitle(a)}
            </button>{i < pane.waitingForYou.length - 1 ? ', ' : '.'}
          {/each}
        {:else if toReview > 0 && toReview <= 3}
          {toReview === 1 ? 'This one needs' : 'These need'} you to choose:
          {#each pane.needALook as a, i (a.id)}
            <button
              class="link"
              onclick={() => {
                pane.openAddon(a.id)
              }}
            >
              {pane.displayTitle(a)}
            </button>{i < pane.needALook.length - 1 ? ', ' : '.'}
          {/each}
        {:else if toReview > 0}
          {plural(toReview, 'addon')} need a look: open one (dashed source) to choose.
        {:else}
          To check one first, open it in the list.
        {/if}
      </span>
    </div>
    {#if toConfirm > 0}
      <button
        class="primary"
        disabled={pane.saving !== null || pane.checking}
        title={pane.checking ? 'Available when the check finishes' : undefined}
        onclick={() => pane.confirmAll()}
      >
        Confirm {toConfirm === 1 ? 'it' : `all ${String(toConfirm)}`}
      </button>
    {/if}
  </div>
{/if}
