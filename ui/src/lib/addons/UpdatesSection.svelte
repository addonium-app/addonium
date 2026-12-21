<script lang="ts">
  // "Updates" for a confirmed addon: which releases it follows, and pinning it.
  import type { AddonReview, InstalledAddon, ReleaseChannel } from '../api'
  import { hasChannels } from '../sources'
  import { usePane } from './pane.svelte'
  import { channelText } from './text'

  let { a, confirmed }: { a: InstalledAddon; confirmed: NonNullable<AddonReview['confirmed']> } =
    $props()

  const pane = usePane()
</script>

<div class="updates">
  <h3>Updates</h3>
  {#if hasChannels[confirmed.source]}
    <label class="channel">
      Get
      <select
        value={confirmed.channel}
        disabled={pane.saving !== null || pane.checking || pane.busyUpdating}
        onchange={(e) => pane.setChannel(a.id, e.currentTarget.value as ReleaseChannel)}
      >
        {#each ['stable', 'beta', 'alpha'] as const as ch (ch)}
          <option value={ch}>{channelText[ch]}</option>
        {/each}
      </select>
    </label>
    {#if confirmed.channel !== 'stable'}
      <p class="muted hint">
        Test versions can have bugs. Switch back to stable releases any time; the next stable
        release then replaces the test version.
      </p>
    {/if}
  {/if}
  <label class="ignore">
    <input
      type="checkbox"
      checked={a.pinned}
      disabled={pane.busyUpdating}
      onchange={(e) => pane.setPinned(a.id, e.currentTarget.checked)}
    />
    Pin at {a.version ?? 'this version'}
  </label>
  <p class="muted hint">
    Addonium keeps this version and won’t update it, not even with Update all.
  </p>
</div>
