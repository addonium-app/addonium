<script lang="ts">
  // An open addon row: about the addon, where it comes from, its updates, and what can be done
  // with it.
  import ExternalLink from '@lucide/svelte/icons/external-link'
  import type { AddonReview, InstalledAddon } from '../api'
  import OriginSection from './OriginSection.svelte'
  import RemoveBlock from './RemoveBlock.svelte'
  import RollbackBlock from './RollbackBlock.svelte'
  import UpdatesSection from './UpdatesSection.svelte'
  import { usePane } from './pane.svelte'
  import { matchedProject, pageLinks } from './review'
  import { listed, plural, reasonText, sourceName } from './text'

  let { a, r }: { a: InstalledAddon; r: AddonReview | undefined } = $props()

  const pane = usePane()
  const links = $derived(pageLinks(a, r))
  const target = $derived(pane.rollbacks[a.id])
</script>

<div class="detail">
  {#if a.author}<p><span class="muted">By</span> {a.author}</p>{/if}
  {#if a.notes}<p class="muted">{a.notes}</p>{/if}
  {#if links.length || a.sourceIds.curseforge}
    <div class="links">
      {#each links as link (link.url)}
        <button onclick={() => pane.open(link.url)}>
          Open on {sourceName[link.source]}
          <ExternalLink size={13} aria-hidden="true" />
        </button>
      {/each}
      {#if a.sourceIds.curseforge && !links.some((l) => l.source === 'curseforge')}
        <span class="muted hint">
          The CurseForge link appears once Addonium matches this addon.
        </span>
      {/if}
    </div>
  {/if}
  {#if a.missingDependencies.length}
    {@const missing = a.missingDependencies}
    <p class="hint warn">
      Requires {listed(missing)}, which {missing.length === 1 ? 'isn’t' : 'aren’t'} installed.
    </p>
  {/if}
  {#if matchedProject(r) && matchedProject(r)?.name !== a.title}
    <p><span class="muted">In the game:</span> {a.title}</p>
  {/if}
  {#if !a.ignored}
    <OriginSection {a} {r} />
  {/if}
  {#if a.ambiguousWith.length}
    <p class="muted">
      Might belong with {a.ambiguousWith.join(' or ')}; Addonium will know once it's matched to its
      source.
    </p>
  {/if}
  {#if !a.ignored && r?.confirmed}
    <UpdatesSection {a} confirmed={r.confirmed} />
  {/if}
  <label class="ignore">
    <input
      type="checkbox"
      checked={a.ignored}
      onchange={(e) => pane.setIgnored(a.id, e.currentTarget.checked)}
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
  {#if !a.ignored && target?.previousVersion}
    <RollbackBlock {a} {r} {target} back={target.previousVersion} />
  {/if}
  <RemoveBlock {a} />
  {#if pane.showAdvanced}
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
