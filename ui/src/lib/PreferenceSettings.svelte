<script lang="ts">
  import { onMount, type Component } from 'svelte'
  import ArchiveRestore from '@lucide/svelte/icons/archive-restore'
  import CloudUpload from '@lucide/svelte/icons/cloud-upload'
  import History from '@lucide/svelte/icons/history'
  import ListTree from '@lucide/svelte/icons/list-tree'
  import Rocket from '@lucide/svelte/icons/rocket'
  import RefreshCw from '@lucide/svelte/icons/refresh-cw'
  import Sparkles from '@lucide/svelte/icons/sparkles'
  import {
    backupLocation,
    chooseBackupFolder,
    chooseSyncFolder,
    launcherGames,
    preferences,
    removeSyncFile,
    syncFileExists,
    revealBackupFolder,
    setPreferences,
    type GameVersion,
    type Preferences,
  } from './api'
  import BackupRestore from './BackupRestore.svelte'
  import { toast } from './toast.svelte'

  /** The groups of choices; Settings shows some per tab, setup shows the default ones. */
  type Section =
    'appUpdates' | 'addonUpdates' | 'beforeLaunch' | 'backups' | 'restore' | 'sync' | 'advanced'

  interface Props {
    sections?: Section[]
  }

  let { sections = ['appUpdates', 'addonUpdates', 'backups', 'sync'] }: Props = $props()

  /** Choices for how many backups to keep. */
  const keepOptions = [3, 5, 10, 20]

  let prefs = $state<Preferences | null>(null)
  let error = $state<string | null>(null)
  let busy = $state(false)
  /** The game versions, in the order the Addons pane shows them (for the startup check). */
  let games = $state<GameVersion[]>([])

  /** The game versions the startup check covers: the chosen ones, or the one shown first. */
  function startupFolders(p: Preferences): string[] {
    const known = p.startupCheckGameVersions.filter((f) => games.some((g) => g.folder === f))
    const first = games[0]?.folder
    return known.length || !first ? known : [first]
  }

  /** Adds or removes a game version from the startup check; at least one stays. */
  function toggleStartupFolder(p: Preferences, folder: string, on: boolean) {
    const now = startupFolders(p)
    const next = games.map((g) => g.folder).filter((f) => (f === folder ? on : now.includes(f)))
    if (!next.length) return
    // Only the first one: stored as the default, so it follows the order if that changes.
    const stored = next.length === 1 && next[0] === games[0]?.folder ? [] : next
    void save({ ...p, startupCheckGameVersions: stored })
  }

  /** Where backups go right now (the chosen folder or the default). */
  let backupsAt = $state<string | null>(null)

  async function refreshBackupLocation() {
    try {
      backupsAt = await backupLocation()
    } catch {
      backupsAt = null
    }
  }

  /** Whether this Mac's sync file is in the folder; checked when the section is shown. */
  let syncFilePresent = $state(false)

  async function refreshSyncFile() {
    if (!sections.includes('sync') || !prefs?.syncFolder) {
      syncFilePresent = false
      return
    }
    try {
      syncFilePresent = await syncFileExists()
    } catch {
      syncFilePresent = false
    }
  }

  onMount(async () => {
    try {
      prefs = await preferences()
      // Setup asks before games are known; then there's nothing to choose yet.
      games = await launcherGames().catch(() => [])
      await refreshBackupLocation()
      await refreshSyncFile()
    } catch {
      error = 'Couldn’t read your preferences.'
    }
  })

  async function pickBackupFolder() {
    if (!prefs) return
    const current = prefs
    try {
      const folder = await chooseBackupFolder()
      if (folder) {
        await save({ ...current, backupFolder: folder })
        await refreshBackupLocation()
      }
    } catch (e) {
      error = typeof e === 'string' ? e : 'Couldn’t open the folder picker.'
    }
  }

  async function useDefaultBackupFolder() {
    if (!prefs) return
    await save({ ...prefs, backupFolder: null })
    await refreshBackupLocation()
  }

  async function removeThisMachinesSyncFile() {
    if (!syncFilePresent) return
    error = null
    busy = true
    try {
      const outcome = await removeSyncFile()
      if (outcome === 'removed') toast('This Mac’s sync file was removed.')
      else if (outcome === 'none') toast('There’s no sync file from this Mac in that folder.')
    } catch (e) {
      error = typeof e === 'string' ? e : 'Couldn’t remove the sync file.'
    } finally {
      busy = false
      await refreshSyncFile()
    }
  }

  async function stopSyncing() {
    if (!prefs) return
    await save({ ...prefs, syncFolder: null })
    syncFilePresent = false
  }

  async function showBackups() {
    error = null
    try {
      await revealBackupFolder()
    } catch (e) {
      error = typeof e === 'string' ? e : 'Couldn’t open the backup folder.'
    }
  }

  /** Saves a change right away; on failure, shows why and keeps the previous value. */
  async function save(next: Preferences) {
    const previous = prefs
    prefs = next
    busy = true
    error = null
    try {
      await setPreferences(next)
    } catch (e) {
      prefs = previous
      error = typeof e === 'string' ? e : 'Couldn’t save that change.'
    } finally {
      busy = false
    }
  }

  async function pickFolder() {
    if (!prefs) return
    const current = prefs
    try {
      const folder = await chooseSyncFolder()
      if (folder) {
        await save({ ...current, syncFolder: folder })
        await refreshSyncFile()
      }
    } catch {
      error = 'Couldn’t open the folder picker.'
    }
  }

  /** Shows a home-relative path, which is easier to read. */
  function shortPath(path: string): string {
    return path.replace(/^\/Users\/[^/]+/, '~')
  }
</script>

{#snippet row(Icon: Component<{ size?: number }>, tone: 'violet' | 'amber', title: string)}
  <span class="art {tone}" aria-hidden="true"><Icon size={22} /></span>
  <h3>{title}</h3>
{/snippet}

{#if prefs}
  {@const p = prefs}
  <div class="prefs">
    {#if sections.includes('appUpdates')}
      <section class="pref">
        {@render row(Sparkles, 'violet', 'Addonium updates')}
        <div class="body">
          <label class="toggle">
            <input
              type="checkbox"
              checked={p.checkAppUpdates}
              disabled={busy}
              onchange={(e) => save({ ...p, checkAppUpdates: e.currentTarget.checked })}
            />
            Check for new versions of Addonium automatically
          </label>
          <p class="note">
            Once a day, Addonium reads a small file from addonium.app. Nothing else is sent. You’re
            always asked before an update is installed.
          </p>
        </div>
      </section>
    {/if}

    {#if sections.includes('addonUpdates')}
      <section class="pref">
        {@render row(RefreshCw, 'amber', 'Addon updates')}
        <div class="body">
          <label class="toggle">
            <input
              type="checkbox"
              checked={p.checkAddonsOnStart}
              disabled={busy}
              onchange={(e) => save({ ...p, checkAddonsOnStart: e.currentTarget.checked })}
            />
            Check for addon updates when Addonium starts
          </label>
          <p class="note">
            Each time you open Addonium, asks your sources about the addons of the game versions
            below: the one it shows first, unless you tick more. Otherwise, it only checks when you
            ask. Updates are installed only when you say so.
          </p>
          {#if p.checkAddonsOnStart && games.length > 1}
            {@const chosen = startupFolders(p)}
            <fieldset class="versions">
              <legend class="note">Game versions to check</legend>
              {#each games as g, i (g.folder)}
                {@const on = chosen.includes(g.folder)}
                <label class="toggle sub">
                  <input
                    type="checkbox"
                    checked={on}
                    disabled={busy || (on && chosen.length === 1)}
                    onchange={(e) => {
                      toggleStartupFolder(p, g.folder, e.currentTarget.checked)
                    }}
                  />
                  {g.label}
                  {#if i === 0}<span class="note inline">(shown first)</span>{/if}
                </label>
              {/each}
            </fieldset>
          {/if}
        </div>
      </section>
    {/if}

    {#if sections.includes('beforeLaunch')}
      <section class="pref">
        {@render row(Rocket, 'amber', 'Before launching')}
        <div class="body">
          <label class="toggle">
            <input
              type="checkbox"
              checked={p.checkAddonsBeforeLaunch}
              disabled={busy}
              onchange={(e) => save({ ...p, checkAddonsBeforeLaunch: e.currentTarget.checked })}
            />
            Check for addon updates before launching
          </label>
          <p class="note">
            When you launch a game version, Addonium asks your sources about its addons. The game
            starts right away; anything new is shown to you, never installed by itself.
          </p>
        </div>
      </section>
    {/if}

    {#if sections.includes('advanced')}
      <section class="pref">
        {@render row(ListTree, 'violet', 'Addon details')}
        <div class="body">
          <label class="toggle">
            <input
              type="checkbox"
              checked={p.showAdvancedAddonInfo}
              disabled={busy}
              onchange={(e) => save({ ...p, showAdvancedAddonInfo: e.currentTarget.checked })}
            />
            Show advanced addon information
          </label>
          <p class="note">
            Folder counts, and how each addon’s folders were grouped. Useful for troubleshooting.
          </p>
        </div>
      </section>
    {/if}

    {#if sections.includes('backups')}
      <section class="pref">
        {@render row(ArchiveRestore, 'violet', 'Backups')}
        <div class="body">
          <label class="toggle">
            <input
              type="checkbox"
              checked={p.backups}
              disabled={busy}
              onchange={(e) => save({ ...p, backups: e.currentTarget.checked })}
            />
            Back up addon settings before changing addons
          </label>
          <p class="note">
            Your addon settings live in the game’s <code>WTF</code> folder. A backup lets you go back
            if an update causes trouble.
          </p>
          {#if p.backups}
            <label class="inline">
              Keep the last
              <select
                value={p.backupsKeep}
                disabled={busy}
                onchange={(e) => save({ ...p, backupsKeep: Number(e.currentTarget.value) })}
              >
                {#each keepOptions as n (n)}<option value={n}>{n}</option>{/each}
              </select>
              backups
            </label>
            {#if backupsAt}
              <p class="folder location">
                Stored in <strong title={backupsAt}>{shortPath(backupsAt)}</strong>
                {#if !p.backupFolder}<span class="note">(the default)</span>{/if}
              </p>
            {/if}
            <div class="actions">
              <button onclick={pickBackupFolder} disabled={busy}>Change…</button>
              <button onclick={showBackups} disabled={busy}>Show in Finder</button>
              {#if p.backupFolder}
                <button onclick={useDefaultBackupFolder} disabled={busy}>Use default</button>
              {/if}
            </div>
            <p class="note">
              Each backup is a copy of the game’s <code>WTF</code> folder (your addon settings), usually
              a few megabytes. Addon files themselves aren’t copied.
            </p>
          {/if}
        </div>
      </section>
    {/if}

    {#if sections.includes('restore') && backupsAt}
      <section class="pref">
        {@render row(History, 'amber', 'Restore a backup')}
        <div class="body">
          <!-- Listed again when the backup folder changes. -->
          {#key backupsAt}<BackupRestore />{/key}
        </div>
      </section>
    {/if}

    {#if sections.includes('sync')}
      <section class="pref">
        {@render row(CloudUpload, 'amber', 'Sync folder')}
        <div class="body">
          <p class="lead">
            Optional, not active yet: choose a folder that Dropbox, OneDrive, iCloud Drive or
            similar keeps in sync. Once sync arrives, Addonium keeps a copy of your setup there, so
            another computer can set itself up the same way. Nothing is written to it yet.
          </p>
          {#if p.syncFolder}
            <p class="folder">
              Syncing to <strong title={p.syncFolder}>{shortPath(p.syncFolder)}</strong>
            </p>
            <div class="actions">
              <button onclick={pickFolder} disabled={busy}>Change…</button>
              <button onclick={stopSyncing} disabled={busy}>Stop syncing</button>
              <!-- aria-disabled, not disabled: WebKit shows no tooltip on disabled buttons. -->
              <button
                onclick={removeThisMachinesSyncFile}
                disabled={busy}
                aria-disabled={!syncFilePresent}
                class:unavailable={!syncFilePresent}
                title={syncFilePresent
                  ? 'Delete this Mac’s file from the sync folder'
                  : 'There’s no sync file from this Mac in that folder yet'}
              >
                Remove sync file
              </button>
            </div>
          {:else}
            <div class="actions">
              <button onclick={pickFolder} disabled={busy}>Choose a folder…</button>
            </div>
          {/if}
          <p class="note">
            It holds which addons you use and where they come from. Never your keys.
          </p>
        </div>
      </section>
    {/if}
  </div>
{/if}

{#if error}<p class="error" role="alert">{error}</p>{/if}

<style>
  .prefs {
    display: grid;
    gap: 2px;
    border-radius: 10px;
    background: var(--border);
    border: 1px solid var(--border);
    overflow: hidden;
  }

  .pref {
    display: grid;
    grid-template-columns: 40px 1fr;
    grid-template-rows: auto 1fr;
    column-gap: 14px;
    padding: 14px 16px;
    background: var(--surface);
  }

  .art {
    grid-row: span 2;
    display: grid;
    place-items: center;
    width: 40px;
    height: 40px;
    border-radius: 10px;
  }

  .art.violet {
    background: color-mix(in srgb, var(--accent) 16%, transparent);
    color: var(--accent);
  }

  .art.amber {
    background: color-mix(in srgb, var(--accent-2) 20%, transparent);
    color: color-mix(in srgb, var(--accent-2) 75%, var(--fg));
  }

  h3 {
    margin: 0 0 4px;
    font-size: 15px;
  }

  .body {
    grid-column: 2;
  }

  .toggle {
    display: flex;
    align-items: center;
    gap: 8px;
    font-weight: 500;
  }

  .inline {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 8px;
  }

  select {
    font: inherit;
    padding: 2px 6px;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--fg);
  }

  .versions {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin: 8px 0 0;
    padding: 0 0 0 26px;
    border: 0;
  }

  .toggle.sub {
    font-weight: 400;
  }

  .note.inline {
    margin: 0;
  }

  .note {
    margin: 4px 0 0;
    font-size: 13px;
    color: var(--muted);
  }

  .lead {
    margin: 0 0 8px;
  }

  .folder {
    margin: 0 0 8px;
    word-break: break-all;
  }

  .folder.location {
    margin: 10px 0 8px;
  }

  .actions {
    display: flex;
    gap: 8px;
  }

  button {
    font: inherit;
    padding: 5px 12px;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--fg);
    cursor: pointer;
  }

  button:disabled,
  button.unavailable {
    opacity: 0.6;
    cursor: default;
  }

  code {
    font-size: 12px;
  }

  .error {
    color: #c0392b;
    margin-top: 10px;
  }
</style>
