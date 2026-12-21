<script lang="ts">
  // "Where it comes from": what matching found, the latest release, and the source menu.
  import type { AddonReview, InstalledAddon } from '../api'
  import UpdateOffer from './UpdateOffer.svelte'
  import { usePane } from './pane.svelte'
  import { fromManagers, offAbove, proposalKey } from './review'
  import { confidenceText, confirmedText, listed, sourceName } from './text'

  let {
    a,
    r,
  }: {
    a: InstalledAddon
    r: AddonReview | undefined
  } = $props()

  const pane = usePane()
</script>

<div class="origin">
  <div class="origin-text">
    <h3>Where it comes from</h3>
    {#if r && r.proposals.length}
      {@const shown = pane.shownProposal(r)}
      {#if shown}
        <p class="hint">
          {#if r.confirmed && proposalKey(r.confirmed) === proposalKey(shown)}
            <strong>Confirmed.</strong>
            {confirmedText[shown.confidence]}
          {:else}
            {confidenceText[shown.confidence]}
          {/if}
          {#if shown.withheld}
            Its author doesn’t let other apps download it from {sourceName[shown.source]}, so
            Addonium can’t update it from there.
          {:else if !shown.sourceUsable}
            {sourceName[shown.source]}
            {pane.offReason(shown.source)}, so Addonium can’t check or download its updates from
            there. {pane.needsKey(shown.source)
              ? 'Add its key in Settings'
              : 'Turn it on in Settings'}, or pick another source.
          {/if}
        </p>
      {/if}
      {#if r.contested.length && !r.confirmed}
        {@const where = r.contested.map((s) => sourceName[s]).join(' and ')}
        <p class="hint">
          {#if fromManagers(r)}
            Your other addon managers name different projects for this addon on
            {where}. Pick the right one.
          {:else}
            More than one project on {where} could be this addon. Pick the right one.
          {/if}
        </p>
      {/if}
      {#if offAbove(r).length && !r.confirmed}
        {@const off = offAbove(r)}
        <p class="muted hint">
          {off.map((s) => `${sourceName[s]} ${pane.offReason(s)}`).join(' and ')}, so
          {off.length === 1 ? 'it isn’t' : 'they aren’t'} suggested first.
        </p>
      {/if}
      {#if r.noRelease.length && !r.confirmed}
        {@const none = r.noRelease.map((s) => sourceName[s])}
        <p class="muted hint">
          {listed(none)}
          {none.length === 1 ? 'has' : 'have'} no stable release of it for this game version{r.preselected
            ? `, so ${sourceName[r.preselected]} is suggested instead`
            : ', so no source is suggested. You can still pick one, and follow its beta releases if it has them'}.
        </p>
      {/if}
      {#if r.withheldAbove.length && r.preselected}
        <p class="muted hint">
          {r.withheldAbove.map((s) => sourceName[s]).join(' and ')}
          {r.withheldAbove.length === 1 ? 'isn’t' : 'aren’t'} suggested first: the author doesn’t let
          other apps download it there.
        </p>
      {:else if !r.preselected && r.proposals.every((p) => p.withheld)}
        <p class="muted hint">
          None of your sources can deliver it: its author only allows downloads on the site itself.
        </p>
      {/if}
    {:else if r?.confirmed}
      <p class="hint">
        <strong>Confirmed:</strong>
        {sourceName[r.confirmed.source]}
        <span class="muted">(project {r.confirmed.projectId})</span>.
        <span class="muted">Check for updates to see its latest release.</span>
      </p>
    {:else if pane.namedButOff(a).length}
      {@const off = pane.namedButOff(a)}
      {@const keyed = off.filter((s) => pane.needsKey(s)).length}
      {@const fix =
        keyed === 0
          ? 'Turn it on'
          : keyed === off.length
            ? 'Add the key'
            : 'Turn them on and add the key'}
      <p class="hint">
        Its files say it comes from {listed(
          off.map((s) => `${sourceName[s]}, which ${pane.offReason(s)}`),
        )}.
        {#if pane.onOpenSources}
          <button type="button" class="link" onclick={pane.onOpenSources}>
            {fix} in Settings → Sources
          </button>, then check for updates.
        {:else}
          {fix} in Settings → Sources, then check for updates.
        {/if}
      </p>
    {:else if pane.checkedNow}
      <p class="muted hint">
        None of your sources has it. Searching for it by hand comes in a later update.
      </p>
    {:else}
      <p class="muted hint">Check for updates (top right) to find where it comes from.</p>
    {/if}
    <UpdateOffer {a} {r} />
  </div>
  {#if r && r.proposals.length}
    {@const shown = pane.shownProposal(r)}
    <div class="pick">
      <label>
        <span class="visually-hidden">Source</span>
        <select
          value={shown ? proposalKey(shown) : ''}
          disabled={pane.saving !== null}
          onchange={(e) => (pane.picked[a.id] = e.currentTarget.value)}
        >
          {#if !shown}
            <option value="" disabled>Pick a project</option>
          {/if}
          {#each r.proposals as p (proposalKey(p))}
            <option value={proposalKey(p)}>
              {sourceName[p.source]}: {p.name}{r.contested.includes(p.source)
                ? ` (${p.projectId})`
                : ''}{p.withheld
                ? ' (downloads withheld)'
                : p.sourceUsable
                  ? ''
                  : pane.needsKey(p.source)
                    ? ' (needs a key)'
                    : ' (turned off)'}
            </option>
          {/each}
        </select>
      </label>
      {#if shown && !(r.confirmed && proposalKey(r.confirmed) === proposalKey(shown))}
        <button
          class="primary"
          disabled={pane.saving !== null || pane.checking}
          onclick={() => pane.confirm(a.id, shown)}
        >
          {r.confirmed ? 'Use this source' : 'Confirm'}
        </button>
      {/if}
      {#if r.confirmed}
        <button disabled={pane.saving !== null || pane.checking} onclick={() => pane.forget(a.id)}>
          Forget
        </button>
      {/if}
    </div>
  {:else if r?.confirmed}
    <div class="pick">
      <button disabled={pane.saving !== null || pane.checking} onclick={() => pane.forget(a.id)}>
        Forget
      </button>
    </div>
  {/if}
</div>
