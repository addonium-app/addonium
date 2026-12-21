<script module lang="ts">
  /**
   * Whether this app session already decided on the startup check (#235), so reopening the pane
   * or switching game versions doesn't check again.
   */
  let startupCheckDecided = false
</script>

<script lang="ts">
  import { onMount } from 'svelte'
  import ChevronRight from '@lucide/svelte/icons/chevron-right'
  import CircleHelp from '@lucide/svelte/icons/circle-help'
  import ExternalLink from '@lucide/svelte/icons/external-link'
  import LoaderCircle from '@lucide/svelte/icons/loader-circle'
  import Package from '@lucide/svelte/icons/package'
  import RefreshCw from '@lucide/svelte/icons/refresh-cw'
  import Search from '@lucide/svelte/icons/search'
  import EmptyState from './EmptyState.svelte'
  import { hasChannels } from './sources'
  import GameIcon from './GameIcon.svelte'
  import StatusIcon from './StatusIcon.svelte'
  import {
    addonReviews,
    addonScan,
    addonsLastChecked,
    checkAddons,
    confirmAddonSource,
    confirmAllAddonSources,
    forgetAddonSource,
    preferences,
    setAddonIgnored,
    setAddonPinned,
    setAddonChannel,
    sourceSetup,
    launcherGames,
    removeAddon,
    rollBackAddon,
    rollbackTargets,
    updateAddons,
    updateAllGameVersions,
    openSourceLink,
    type AddonCheck,
    type AddonStatus,
    type AllVersionsProgress,
    type AddonReview,
    type AddonScan,
    type GameVersion,
    type GroupReason,
    type InstalledAddon,
    type InstalledRelease,
    type Proposal,
    type ReleaseChannel,
    type Source,
    type SourceLink,
    type SourceState,
    type UpdateProgress,
  } from './api'
  import { toast } from './toast.svelte'
  import { describeCheckedOn } from './updates.svelte'

  interface Props {
    /** Selected game version folder; the Launcher sets it when linking here. */
    selected: string | null
    /** Opens Settings on the Sources tab. */
    onOpenSources?: () => void
  }

  let { selected = $bindable(), onOpenSources }: Props = $props()

  let games = $state<GameVersion[] | null>(null)
  let scan = $state<AddonScan | null>(null)
  /** When this game version's addons were last checked for updates (ms), if ever. */
  let lastChecked = $state<number | null>(null)
  /** Folder-level detail is for troubleshooting; most players don't need it (#118). */
  let showAdvanced = $state(false)
  let ignoreError = $state<string | null>(null)

  const ignoredCount = $derived((scan?.addons ?? []).filter((a) => a.ignored).length)

  /** What matching found per addon (by main folder): this session's check and confirmations. */
  let reviews = $state<Record<string, AddonReview>>({})
  /** Whether this game version was checked this session, so an empty review means "not found". */
  let checkedNow = $state(false)
  let checking = $state(false)
  /** Rows the running check hasn't finished with yet. */
  let waiting = $state<Record<string, true>>({})
  /** An addon whose source is being confirmed or forgotten. */
  let saving = $state<string | null>(null)
  /** The proposal picked in each addon's source menu (`source:projectId`), when changed. */
  let picked = $state<Record<string, string>>({})

  const proposalKey = (p: { source: Source; projectId: string }) => `${p.source}:${p.projectId}`
  const sure = (p: Proposal | undefined) =>
    p !== undefined && (p.confidence === 'high' || p.confidence === 'certain')

  function setReviews(list: AddonReview[]) {
    reviews = Object.fromEntries(list.map((r) => [r.addon, r]))
  }

  /**
   * The proposal the source menu shows: the user's pick, else the confirmed one, else the
   * preselected one. When projects are contested and nothing is preselected, none: the user picks.
   */
  function shownProposal(r: AddonReview): Proposal | undefined {
    const key = picked[r.addon] ?? (r.confirmed ? proposalKey(r.confirmed) : null)
    return (
      r.proposals.find((p) => proposalKey(p) === key) ??
      r.proposals.find((p) => p.source === r.preselected) ??
      (r.contested.length ? undefined : r.proposals[0])
    )
  }

  /** The project an addon is known as: its confirmed one, or a sure preselected match. */
  function matchedProject(r: AddonReview | undefined): Proposal | undefined {
    if (!r) return undefined
    if (r.confirmed) {
      const c = r.confirmed
      return r.proposals.find((p) => p.source === c.source && p.projectId === c.projectId)
    }
    const best = r.proposals.find((p) => p.source === r.preselected)
    return sure(best) ? best : undefined
  }

  /** Not confirmed yet, and sure enough for "Confirm all" (mirrors `AddonReview::confirmable_in_bulk`). */
  const bulkReady = (r: AddonReview) =>
    r.confirmed === null &&
    r.contested.length === 0 &&
    sure(r.proposals.find((p) => p.source === r.preselected))

  /** Not confirmed, not sure enough for "Confirm all", but found where the user could get it. */
  const toLookAt = (r: AddonReview) =>
    r.confirmed === null && !bulkReady(r) && r.proposals.some((p) => !p.withheld)

  const toConfirm = $derived(
    (scan?.addons ?? []).filter((a) => {
      const r = reviews[a.id]
      return !a.ignored && r !== undefined && bulkReady(r)
    }).length,
  )

  /** Addons the banner is about (sure matches, then ones to look at), named when there are few. */
  const waitingForYou = $derived(
    (scan?.addons ?? []).filter((a) => {
      const r = reviews[a.id]
      return !a.ignored && r !== undefined && (bulkReady(r) || toLookAt(r))
    }),
  )

  /** Opens an addon's row (its details scroll into view). */
  function openAddon(id: string) {
    const row = document.querySelector<HTMLDetailsElement>(
      `details[data-addon="${CSS.escape(id)}"]`,
    )
    if (row) row.open = true
  }

  /** Unconfirmed matches that need the user to look at them: not sure enough for Confirm all. */
  /** Addons whose source the user has to choose (dashed source); named in the banner (#247). */
  const needALook = $derived(
    (scan?.addons ?? []).filter((a) => {
      const r = reviews[a.id]
      return !a.ignored && r !== undefined && toLookAt(r)
    }),
  )
  const toReview = $derived(needALook.length)

  const displayTitle = (a: InstalledAddon) => matchedProject(reviews[a.id])?.name ?? a.title

  function outcome(result: AddonCheck): string {
    const n = result.reviews.length
    if (n === 0) return 'There are no addons to check.'
    const updates = result.reviews.filter((r) => r.update?.status === 'updateAvailable').length
    const unconfirmed = result.reviews.filter((r) => r.confirmed === null)
    const ready = unconfirmed.filter(bulkReady).length
    const unsure = unconfirmed.filter(toLookAt).length
    const missing = unconfirmed.length - ready - unsure
    const parts = [
      updates ? `${plural(updates, 'update')} available` : '',
      ready ? `${String(ready)} ready to confirm` : '',
      unsure ? `${String(unsure)} to look at` : '',
      missing ? `${String(missing)} not found` : '',
    ].filter(Boolean)
    if (parts.length === 0) return `Checked ${plural(n, 'addon')}. Everything is up to date.`
    return `Checked ${plural(n, 'addon')}: ${parts.join(', ')}.`
  }

  /** The row's icon: a confirmed addon's update check, where it says more than the scan. */
  function rowStatus(a: InstalledAddon, r: AddonReview | undefined): AddonStatus {
    // A pinned addon shows no update: it stays at its installed version.
    const update = a.ignored || a.pinned ? undefined : r?.update?.status
    if (update === 'updateAvailable') return 'updateAvailable'
    // An out-of-date interface still matters when the latest release is installed.
    if (update === 'upToDate' && a.status !== 'outOfDate') return 'upToDate'
    return a.status
  }

  const updateCount = $derived(
    (scan?.addons ?? []).filter((a) => rowStatus(a, reviews[a.id]) === 'updateAvailable').length,
  )

  /**
   * Whether Addonium can install the addon's update: confirmed, newer, and downloadable. An addon
   * whose files were changed can't be compared with any release, but can still be replaced with
   * the latest one after the user confirms (#234).
   */
  const canUpdate = (a: InstalledAddon, r: AddonReview | undefined) =>
    !a.ignored &&
    !a.pinned &&
    r?.confirmed != null &&
    (r.update?.status === 'updateAvailable' || replaceable(r)) &&
    r.update?.latest != null &&
    !r.update.latest.withheld

  /** Modified locally, so the installed release is unknown: offered as a replacement (#234). */
  const replaceable = (r: AddonReview | undefined) =>
    r?.local.kind === 'modifiedLocally' && r.update?.status === 'unknown'

  /**
   * What "Update all" updates: everything updatable except locally modified addons (mirrors
   * `AddonReview::updatable_in_bulk`, which "Update all game versions" uses).
   */
  const updatable = $derived(
    (scan?.addons ?? []).filter(
      (a) => canUpdate(a, reviews[a.id]) && reviews[a.id]?.local.kind !== 'modifiedLocally',
    ),
  )

  /** "Update all game versions": where it got to, while it runs. */
  let allVersions = $state<AllVersionsProgress | { kind: 'starting' } | null>(null)

  function allVersionsText(p: AllVersionsProgress | { kind: 'starting' }): string {
    if (p.kind === 'starting') return 'Starting…'
    const label = games?.find((g) => g.folder === p.folder)?.label ?? p.folder
    return p.kind === 'checking'
      ? `Checking ${label}…`
      : `Updating ${plural(p.count, 'addon')} in ${label}…`
  }

  async function updateEverywhere() {
    if (allVersions || checking || busyUpdating) return
    allVersions = { kind: 'starting' }
    try {
      const results = await updateAllGameVersions((p) => (allVersions = p))
      const updated = results.reduce((n, r) => n + r.updated.length, 0)
      if (results.length === 0) {
        toast('No game version has addons with a confirmed source yet.')
      } else if (updated === 0) {
        toast(`Checked ${plural(results.length, 'game version')}. Nothing to update.`)
      } else {
        const where = results.filter((r) => r.updated.length > 0).map((r) => r.label)
        toast(`Updated ${plural(updated, 'addon')} in ${listed(where)}.`)
      }
      for (const r of results) {
        if (r.error) toast(`${r.label}: ${r.error}`, 'error')
        if (r.failed.length > 0) {
          toast(
            `${r.label}: couldn’t update ${listed(r.failed.map((f) => f.addon))}. Open ${r.label} to see why.`,
            'error',
          )
        }
        for (const s of r.unreachable) {
          toast(`${r.label}: couldn’t reach ${sourceName[s]}, so its updates are missing.`, 'error')
        }
      }
      const folder = selected
      if (folder && results.some((r) => r.folder === folder)) {
        const [fresh, list, at] = await Promise.all([
          addonScan(folder),
          addonReviews(folder),
          addonsLastChecked(folder),
        ])
        if (selected !== folder) return
        scan = fresh
        setReviews(list)
        lastChecked = at
        checkedNow = true
        await loadRollbacks(folder)
      }
    } catch (e) {
      toast(typeof e === 'string' ? e : 'Couldn’t update the game versions. Try again.', 'error')
    } finally {
      allVersions = null
    }
  }

  /** Rows being updated, by main folder, with how far they got. */
  let updating = $state<Record<string, UpdateProgress | { kind: 'queued' }>>({})
  const busyUpdating = $derived(Object.keys(updating).length > 0)
  /** The locally modified addon whose "replace my changes?" question is showing. */
  let confirmingOverwrite = $state<string | null>(null)

  function progressText(p: UpdateProgress | { kind: 'queued' } | undefined): string {
    switch (p?.kind) {
      case undefined:
        return ''
      case 'queued':
        return 'Waiting…'
      case 'downloading':
        return p.total
          ? `Downloading ${String(Math.floor((p.received / p.total) * 100))}%`
          : 'Downloading…'
      default:
        return 'Installing…'
    }
  }

  /** Updates addons (by main folder); `overwrite` are modified ones the user agreed to replace. */
  /** Folders each addon's new release no longer has, while the user decides (#171). */
  let confirmingDrop = $state<Record<string, string[]>>({})

  const listed = (names: string[]) =>
    names.length < 3
      ? names.join(' and ')
      : `${names.slice(0, -1).join(', ')} and ${names[names.length - 1] ?? ''}`

  async function runUpdates(
    addons: string[],
    overwrite: string[] = [],
    removeDropped: string[] = [],
  ) {
    const folder = selected
    if (!folder || addons.length === 0 || busyUpdating || checking || allVersions) return
    confirmingOverwrite = null
    confirmingDrop = Object.fromEntries(
      Object.entries(confirmingDrop).filter(([k]) => !addons.includes(k)),
    )
    updating = Object.fromEntries(addons.map((a) => [a, { kind: 'queued' as const }]))
    try {
      const batch = await updateAddons(folder, addons, overwrite, removeDropped, (p) => {
        if (selected !== folder) return
        if (p.kind === 'updated' || p.kind === 'failed') {
          updating = Object.fromEntries(Object.entries(updating).filter(([k]) => k !== p.addon))
        } else {
          updating[p.addon] = p
        }
      })
      if (selected !== folder) return
      const [fresh, list] = await Promise.all([addonScan(folder), addonReviews(folder)])
      if (selected !== folder) return
      scan = fresh
      setReviews(list)
      await loadRollbacks(folder)
      // Replacing changed files (#234) is said as such, not as an update (#247).
      const replaced = batch.updated.filter((a) => overwrite.includes(a))
      const plainCount = batch.updated.length - replaced.length
      const titles = replaced.map((id) => {
        const a = fresh.addons.find((x) => x.id === id)
        return a ? displayTitle(a) : id
      })
      if (replaced.length > 0) {
        toast(
          plainCount > 0
            ? `Updated ${plural(plainCount, 'addon')} and replaced ${listed(titles)}.`
            : `Replaced ${listed(titles)} with the latest release.`,
        )
      } else if (plainCount > 0) {
        toast(`Updated ${plural(plainCount, 'addon')}.`)
      }
      if (batch.movedToTrash.length > 0) {
        toast(
          `Moved ${listed(batch.movedToTrash)} to the Trash: the new release no longer includes ${
            batch.movedToTrash.length === 1 ? 'it' : 'them'
          }.`,
        )
      }
      if (batch.keptWithPrevious.length > 0) {
        toast(
          `${listed(batch.keptWithPrevious)} ${
            batch.keptWithPrevious.length === 1 ? 'isn’t' : 'aren’t'
          } in this version, so ${
            batch.keptWithPrevious.length === 1 ? 'it was' : 'they were'
          } kept with the version it replaced, for rolling back.`,
        )
      }
      if (batch.leftInPlace.length > 0) {
        toast(
          `Couldn’t move ${listed(batch.leftInPlace)} to the Trash, so ${
            batch.leftInPlace.length === 1 ? 'it’s' : 'they’re'
          } still in your AddOns folder.`,
          'error',
        )
      }
      for (const f of batch.failed) {
        const a = scan.addons.find((x) => x.id === f.addon)
        const name = a ? displayTitle(a) : f.addon
        if (f.wouldRemove.length > 0) {
          // Not an error: the user decides in the addon's details.
          confirmingDrop[f.addon] = f.wouldRemove
          toast(
            `${name}: the new release no longer includes ${listed(f.wouldRemove)}. Open ${name} to choose what to do.`,
            'error',
          )
        } else {
          // Found changed since Addonium installed it, just now (#215): ask, as for any
          // locally modified addon.
          if (addons.length === 1 && reviews[f.addon]?.local.kind === 'modifiedLocally') {
            confirmingOverwrite = f.addon
          }
          const unchanged = /nothing was changed/i.test(f.message) ? '' : ' Nothing was changed.'
          toast(`Couldn’t update ${name}: ${f.message}.${unchanged}`, 'error')
        }
      }
    } catch (e) {
      toast(typeof e === 'string' ? e : 'Couldn’t update the addons. Nothing was changed.', 'error')
    } finally {
      updating = {}
    }
  }

  /** The addon whose "move to the Trash?" question is showing, and the one being removed. */
  let confirmingRemove = $state<string | null>(null)
  let removing = $state<string | null>(null)

  async function remove(a: InstalledAddon) {
    const folder = selected
    if (!folder || removing || busyUpdating || checking) return
    removing = a.id
    try {
      await removeAddon(folder, a.id)
      if (selected !== folder) return
      const [fresh, list] = await Promise.all([addonScan(folder), addonReviews(folder)])
      if (selected !== folder) return
      scan = fresh
      setReviews(list)
      void loadRollbacks(folder)
      toast(`Moved ${displayTitle(a)} to the Trash.`)
    } catch (e) {
      toast(
        `Couldn’t remove ${displayTitle(a)}: ${typeof e === 'string' ? e : 'something went wrong'}.`,
        'error',
      )
    } finally {
      removing = null
      confirmingRemove = null
    }
  }

  function updateOne(a: InstalledAddon) {
    if (reviews[a.id]?.local.kind === 'modifiedLocally') {
      confirmingOverwrite = a.id
      return
    }
    void runUpdates([a.id])
  }

  /** Addons that can be rolled back (by main folder): Addonium installed a release before this one. */
  let rollbacks = $state<Record<string, InstalledRelease>>({})
  /** The addon whose "roll back?" question is showing. */
  let confirmingRollback = $state<string | null>(null)
  /** Folders the earlier release doesn't have, while the user decides (as for updates, #171). */
  let rollbackDrop = $state<Record<string, string[]>>({})
  /** Earlier releases the source no longer offers, found when rolling back failed this session. */
  let rollbackGone = $state<Record<string, string>>({})
  const rollbackKey = (t: InstalledRelease) => `${t.addon}\n${t.previousReleaseId ?? ''}`

  async function loadRollbacks(folder: string) {
    try {
      const list = await rollbackTargets(folder)
      if (selected === folder) rollbacks = Object.fromEntries(list.map((t) => [t.addon, t]))
    } catch {
      // No rollback offered; the rest of the pane still works.
      if (selected === folder) rollbacks = {}
    }
  }

  /** Rolls one addon back to the release Addonium installed before; the user confirmed. */
  async function rollBack(a: InstalledAddon, target: InstalledRelease, removeDropped = false) {
    const folder = selected
    const version = target.previousVersion
    if (!folder || !version || busyUpdating || checking || removing) return
    confirmingRollback = null
    rollbackDrop = Object.fromEntries(Object.entries(rollbackDrop).filter(([k]) => k !== a.id))
    const overwrite = reviews[a.id]?.local.kind === 'modifiedLocally'
    updating = { [a.id]: { kind: 'queued' } }
    try {
      const batch = await rollBackAddon(folder, a.id, overwrite, removeDropped, (p) => {
        if (selected !== folder) return
        if (p.kind !== 'updated' && p.kind !== 'failed') updating[p.addon] = p
      })
      if (selected !== folder) return
      const [fresh, list] = await Promise.all([addonScan(folder), addonReviews(folder)])
      if (selected !== folder) return
      scan = fresh
      setReviews(list)
      await loadRollbacks(folder)
      if (batch.updated.length > 0) toast(`Rolled ${displayTitle(a)} back to ${version}.`)
      if (batch.movedToTrash.length > 0) {
        toast(
          `Moved ${listed(batch.movedToTrash)} to the Trash: ${version} doesn’t include ${
            batch.movedToTrash.length === 1 ? 'it' : 'them'
          }.`,
        )
      }
      if (batch.keptWithPrevious.length > 0) {
        toast(
          `${listed(batch.keptWithPrevious)} ${
            batch.keptWithPrevious.length === 1 ? 'isn’t' : 'aren’t'
          } in this version, so ${
            batch.keptWithPrevious.length === 1 ? 'it was' : 'they were'
          } kept with the version it replaced, for rolling back.`,
        )
      }
      if (batch.leftInPlace.length > 0) {
        toast(
          `Couldn’t move ${listed(batch.leftInPlace)} to the Trash, so ${
            batch.leftInPlace.length === 1 ? 'it’s' : 'they’re'
          } still in your AddOns folder.`,
          'error',
        )
      }
      for (const f of batch.failed) {
        if (f.wouldRemove.length > 0) {
          rollbackDrop[a.id] = f.wouldRemove
          continue
        }
        if (/no longer offers/i.test(f.message)) rollbackGone[rollbackKey(target)] = f.message
        const unchanged = /nothing was changed/i.test(f.message) ? '' : ' Nothing was changed.'
        toast(`Couldn’t roll back ${displayTitle(a)}: ${f.message}.${unchanged}`, 'error')
      }
    } catch (e) {
      toast(
        `Couldn’t roll back ${displayTitle(a)}: ${typeof e === 'string' ? e : 'something went wrong'}. Nothing was changed.`,
        'error',
      )
    } finally {
      updating = {}
    }
  }

  const channelName = { stable: '', beta: 'beta ', alpha: 'alpha ' } as const

  /** Matches this game version's addons to their sources; the user clicked the check button. */
  /**
   * Checks the selected game version's addons. `quiet`: the check at startup (#235), which shows
   * its results like any other but no error messages; the rows and "last checked" say what's
   * known.
   */
  async function check(quiet = false) {
    const folder = selected
    if (!folder || checking || allVersions) return
    checking = true
    waiting = Object.fromEntries(
      (scan?.addons ?? []).filter((a) => !a.ignored).map((a) => [a.id, true] as const),
    )
    try {
      const result = await checkAddons(folder, ({ review, pending }) => {
        if (selected !== folder) return
        reviews[review.addon] = review
        if (!pending) {
          waiting = Object.fromEntries(Object.entries(waiting).filter(([k]) => k !== review.addon))
        }
      })
      const list = await addonReviews(folder)
      // Addons found to ship in one download are one addon from now on (#159).
      const regrouped = result.regrouped ? await addonScan(folder) : null
      if (selected !== folder) return
      if (regrouped) scan = regrouped
      lastChecked = result.checkedMs
      checkedNow = true
      picked = {}
      setReviews(list)
      toast(outcome(result))
      if (quiet) return
      for (const f of result.failures) {
        toast(
          `Couldn’t reach ${sourceName[f.source]}, so its matches are missing. Try again later.`,
          'error',
        )
      }
      // Another manager's records couldn't be read, so they didn't help recognise addons (#221).
      for (const f of result.importFailures) {
        toast(`${f.reason} ${f.advice}`, 'error')
      }
    } catch (e) {
      if (!quiet)
        toast(typeof e === 'string' ? e : 'Couldn’t check the addons. Try again.', 'error')
    } finally {
      checking = false
      waiting = {}
    }
  }

  /** The "check when Addonium starts" setting, once read (#235); null until then. */
  let checkOnStart = $state<boolean | null>(null)
  /** The game versions the startup check covers (#254); empty: the one shown first. */
  let startupFolders: string[] = []
  /** Updates the startup check found in game versions other than the one shown, by folder. */
  let elsewhere = $state<Record<string, number>>({})
  /** Whether the sources' settings were read (or couldn't be). */
  let sourcesRead = $state(false)
  /** The game version whose reviews were read (or couldn't be). */
  let reviewsReadFor = $state<string | null>(null)

  // Once per app session, when the setting is on: check the game versions the user chose (the
  // one shown at startup unless they chose others, #254), as the check button does. Only once
  // the shown one's addons and reviews are read, only game versions with a confirmed addon, and
  // only if a source can be used, so a fresh setup sends nothing by itself (hard rule 8).
  $effect(() => {
    if (startupCheckDecided || checkOnStart === null || !sourcesRead) return
    const folder = selected
    if (!folder || !scan || !games || reviewsReadFor !== folder || checking || allVersions) return
    startupCheckDecided = true
    const usable = sourceStates.some(
      (s) => s.enabled && s.available && (s.key !== 'required' || s.hasKey),
    )
    if (!checkOnStart || !usable) return
    const known = new Set(games.map((g) => g.folder))
    const chosen = startupFolders.filter((f) => known.has(f))
    void startupCheck(folder, chosen.length ? chosen : [folder])
  })

  /** The startup check: the shown game version as the check button does, then the others. */
  async function startupCheck(shown: string, folders: string[]) {
    if (folders.includes(shown) && Object.values(reviews).some((r) => r.confirmed != null)) {
      await check(true)
    }
    for (const folder of folders.filter((f) => f !== shown)) {
      try {
        const list = await addonReviews(folder)
        if (!list.some((r) => r.confirmed != null)) continue
        const result = await checkAddons(folder)
        const updates = result.reviews.filter((r) => r.update?.status === 'updateAvailable').length
        // Opened meanwhile: its own list shows the results.
        if (updates > 0 && selected !== folder) elsewhere = { ...elsewhere, [folder]: updates }
      } catch {
        // Quiet, like the shown game version's startup check.
      }
    }
  }

  /** Saves a confirmation change; returns the updated reviews, or null if it failed. */
  async function changeSource(
    addon: string,
    run: (folder: string) => Promise<AddonReview[]>,
  ): Promise<AddonReview[] | null> {
    const folder = selected
    if (!folder || saving) return null
    saving = addon
    try {
      const list = await run(folder)
      if (selected !== folder) return null
      picked = Object.fromEntries(Object.entries(picked).filter(([k]) => k !== addon))
      setReviews(list)
      // Rollback needs the confirmed source to be the one the earlier release came from.
      void loadRollbacks(folder)
      return list
    } catch (e) {
      toast(typeof e === 'string' ? e : 'Couldn’t save that change. Try again.', 'error')
      return null
    } finally {
      saving = null
    }
  }

  const confirm = (addon: string, p: Proposal) =>
    changeSource(addon, (folder) => confirmAddonSource(folder, addon, p.source, p.projectId))
  const forget = (addon: string) =>
    changeSource(addon, (folder) => forgetAddonSource(folder, addon))
  const setChannel = (addon: string, channel: ReleaseChannel) =>
    changeSource(addon, (folder) => setAddonChannel(folder, addon, channel))

  const channelText: Record<ReleaseChannel, string> = {
    stable: 'Stable releases',
    beta: 'Beta and stable',
    alpha: 'Everything, alphas included',
  }

  async function setPinned(id: string, pinned: boolean) {
    const folder = selected
    const addon = scan?.addons.find((a) => a.id === id)
    if (!folder || !addon) return
    addon.pinned = pinned
    try {
      await setAddonPinned(folder, id, pinned)
    } catch {
      addon.pinned = !pinned
      toast('Couldn’t save that change. Try again.', 'error')
    }
  }

  async function confirmAll() {
    const confirmed = (list: AddonReview[]) => list.filter((r) => r.confirmed !== null).length
    const before = confirmed(Object.values(reviews))
    const list = await changeSource('*', confirmAllAddonSources)
    if (list) toast(`Confirmed ${plural(confirmed(list) - before, 'addon')}.`)
  }

  const confidenceText: Record<Proposal['confidence'], string> = {
    certain: 'Your files are exactly a release from this project.',
    high: 'A sure match.',
    medium: 'A likely match. Check it’s the right addon before confirming.',
    low: 'A guess from its name.',
  }

  /** The same, once the user confirmed that proposal: no "before confirming" advice (#247). */
  const confirmedText: Record<Proposal['confidence'], string> = {
    ...confidenceText,
    medium: 'A likely match.',
  }

  /** The sources' settings, to say why a proposal's source can't be used. */
  let sourceStates = $state<SourceState[]>([])

  /** Whether a source that can't be used now is missing its key (else it's turned off). */
  function needsKey(source: Source): boolean {
    const state = sourceStates.find((s) => s.source === source)
    return state?.key === 'required' && !state.hasKey
  }

  /** Why a proposal's source can't be used now, after its name. */
  const offReason = (source: Source) => (needsKey(source) ? 'needs a key' : 'is turned off')

  /** Whether a source is turned on and has the key it needs, as far as the UI knows. */
  function usable(source: Source): boolean {
    const state = sourceStates.find((s) => s.source === source)
    return !!state && state.enabled && state.available && (state.key !== 'required' || state.hasKey)
  }

  /**
   * Sources whose project ID the addon's TOC declares but that can't be used now (#246): the
   * addon comes from there, so say so instead of "none of your sources has it". From the TOC
   * alone; nothing is sent to these sources.
   */
  function namedButOff(a: InstalledAddon): Source[] {
    if (!sourcesRead || !sourceStates.length) return []
    const ids = a.sourceIds
    const named: Source[] = []
    if (ids.tukui) named.push('tukui')
    if (ids.curseforge) named.push('curseforge')
    if (ids.wago) named.push('wago')
    if (ids.wowinterface) named.push('wowinterface')
    return named.filter((s) => !usable(s))
  }

  /** Sources ordered above the preselected one that can't be used now. */
  function offAbove(r: AddonReview): Source[] {
    const at = r.proposals.findIndex((p) => p.source === r.preselected)
    const above = at < 0 ? [] : r.proposals.slice(0, at)
    return [...new Set(above.filter((p) => !p.sourceUsable).map((p) => p.source))]
  }

  /** Whether other managers' records are what disagree about the contested projects. */
  const fromManagers = (r: AddonReview) =>
    r.proposals
      .filter((p) => r.contested.includes(p.source))
      .every((p) => p.matchedBy === 'imported')

  onMount(() => {
    sourceSetup()
      .then((states) => {
        sourceStates = states
      })
      .catch(() => {
        // The reasons fall back to "turned off".
      })
      .finally(() => {
        sourcesRead = true
      })
    preferences()
      .then((p) => {
        showAdvanced = p.showAdvancedAddonInfo
        startupFolders = p.startupCheckGameVersions
        checkOnStart = p.checkAddonsOnStart
      })
      .catch(() => {
        // Keep the simple view, and don't check by itself.
        checkOnStart = false
      })
  })

  /** When a row opens, scroll just enough to show its details (they may start below the fold). */
  function revealDetails(event: Event) {
    const details = event.currentTarget as HTMLDetailsElement
    if (!details.open) return
    const reduce = window.matchMedia('(prefers-reduced-motion: reduce)').matches
    details.scrollIntoView({ block: 'nearest', behavior: reduce ? 'auto' : 'smooth' })
  }

  async function setIgnored(id: string, ignored: boolean) {
    const folder = selected
    const current = scan
    if (!folder || !current) return
    const addon = current.addons.find((a) => a.id === id)
    if (!addon) return
    addon.ignored = ignored
    ignoreError = null
    try {
      await setAddonIgnored(folder, id, ignored)
    } catch {
      addon.ignored = !ignored
      ignoreError = 'Couldn’t save that change. Try again.'
    }
  }
  let error = $state<string | null>(null)
  let linkError = $state<string | null>(null)
  let query = $state('')

  const reasonText: Record<GroupReason, string> = {
    root: 'Main folder',
    hint: 'Names this addon in its TOC',
    sharedSourceId: 'Same project ID',
    siblingPrefix: 'Same name prefix as its siblings',
    prefixDependency: 'Requires the main folder',
    nameExtension: 'Named after the main folder',
    sameRelease: 'Comes in the same download',
  }

  const sourceName: Record<Source, string> = {
    curseforge: 'CurseForge',
    wago: 'Wago',
    wowinterface: 'WoWInterface',
    github: 'GitHub',
    tukui: 'Tukui',
  }

  const selectedGame = $derived(games?.find((g) => g.folder === selected) ?? null)

  const filtered = $derived.by(() => {
    const addons = scan?.addons ?? []
    const q = query.trim().toLowerCase()
    if (!q) return addons
    return addons.filter(
      (a) =>
        a.title.toLowerCase().includes(q) ||
        displayTitle(a).toLowerCase().includes(q) ||
        a.folders.some((f) => f.name.toLowerCase().includes(q)),
    )
  })

  const folderCount = $derived(
    (scan?.addons ?? []).reduce((n, a) => n + a.folders.length, 0) + (scan?.unloadable.length ?? 0),
  )

  onMount(async () => {
    try {
      games = await launcherGames()
      if (!games.some((g) => g.folder === selected)) {
        selected = (games.find((g) => g.state === 'installed') ?? games[0])?.folder ?? null
      }
    } catch (e) {
      error = typeof e === 'string' ? e : 'Discovery failed.'
    }
  })

  // Load the selected game version's addons; ignore responses for an earlier selection.
  $effect(() => {
    const folder = selected
    if (!folder) return
    let current = true
    scan = null
    error = null
    lastChecked = null
    reviews = {}
    picked = {}
    rollbacks = {}
    confirmingRollback = null
    rollbackDrop = {}
    checkedNow = false
    void loadRollbacks(folder)
    addonReviews(folder)
      .then((list) => {
        if (!current) return
        setReviews(list)
        // Proposals only exist after a check this session.
        checkedNow = list.some((r) => r.proposals.length > 0)
      })
      .catch(() => {
        // Shown as not matched; a check fetches them again.
      })
      .finally(() => {
        if (current) reviewsReadFor = folder
      })
    addonsLastChecked(folder)
      .then((at) => {
        if (current) lastChecked = at
      })
      .catch(() => {
        // Unknown: shown as not checked.
      })
    addonScan(folder)
      .then((result) => {
        if (current) scan = result
      })
      .catch((e: unknown) => {
        if (current) error = typeof e === 'string' ? e : "Couldn't read the addons."
      })
    return () => {
      current = false
    }
  })

  const dateFormat = new Intl.DateTimeFormat(undefined, {
    day: 'numeric',
    month: 'short',
    year: 'numeric',
  })
  const date = (ms: number | null) => (ms === null ? '—' : dateFormat.format(new Date(ms)))

  /** Pages on source sites: the TOC's links, plus project pages a check found. */
  function pageLinks(a: InstalledAddon, r: AddonReview | undefined): SourceLink[] {
    const links = [...a.links]
    for (const p of r?.proposals ?? []) {
      if (p.url && !links.some((l) => l.source === p.source)) {
        links.push({ source: p.source, url: p.url })
      }
    }
    return links
  }

  async function open(url: string) {
    try {
      await openSourceLink(url)
      linkError = null
    } catch {
      linkError = "Couldn't open the link."
    }
  }

  const plural = (n: number, word: string, many = `${word}s`) =>
    `${String(n)} ${n === 1 ? word : many}`
</script>

{#if games !== null && games.length === 0}
  <div class="pane-body">
    <EmptyState
      icon={Package}
      title="No World of Warcraft found"
      text="Install World of Warcraft through Battle.net, then come back here."
    />
  </div>
{:else}
  <div class="toolbar">
    {#if games}
      <div class="switcher" role="group" aria-label="Game version">
        {#each games as g (g.folder)}
          <button
            class:selected={g.folder === selected}
            aria-pressed={g.folder === selected}
            onclick={() => {
              selected = g.folder
              elsewhere = Object.fromEntries(
                Object.entries(elsewhere).filter(([f]) => f !== g.folder),
              )
            }}
          >
            <GameIcon folder={g.folder} size={20} />
            {g.label}
            {#if elsewhere[g.folder]}
              <span class="count" title="Updates found when Addonium started">
                {elsewhere[g.folder]}
                <span class="visually-hidden">
                  {elsewhere[g.folder] === 1 ? 'update' : 'updates'}
                </span>
              </span>
            {/if}
          </button>
        {/each}
      </div>
      {#if games.length > 1}
        <button
          class="all-versions"
          disabled={allVersions !== null || checking || busyUpdating}
          onclick={updateEverywhere}
          aria-live="polite"
          title="Check every game version for updates, then update them"
        >
          {#if allVersions}
            <span class="spin" aria-hidden="true"><LoaderCircle size={14} /></span>
            {allVersionsText(allVersions)}
          {:else}
            Update all game versions
          {/if}
        </button>
      {/if}
    {/if}
    <label class="search">
      <Search size={14} aria-hidden="true" />
      <span class="visually-hidden">Search addons</span>
      <input type="search" placeholder="Search" bind:value={query} />
    </label>
  </div>

  {#if error}
    <p class="error" role="alert">{error}</p>
  {:else if scan === null}
    <p class="muted status-line">Reading addons…</p>
  {:else if scan.addons.length === 0}
    <div class="pane-body">
      <EmptyState
        icon={Package}
        title="No addons yet"
        text={`${selectedGame?.label ?? 'This game version'} has no addons installed.`}
      />
    </div>
  {:else}
    <p class="muted status-line">
      {plural(scan.addons.length, 'addon')}{#if ignoredCount > 0}&nbsp;({ignoredCount} ignored){/if}{#if showAdvanced}
        · {plural(folderCount, 'folder')}{/if}
      {#if query && filtered.length !== scan.addons.length}· {filtered.length} shown{/if}
      {#if updateCount > 0}
        · {plural(updateCount, 'update')} available
      {/if}
      {#if updatable.length > 0 || busyUpdating}
        <button
          class="primary update-all"
          disabled={busyUpdating || checking || allVersions !== null}
          onclick={() => runUpdates(updatable.map((a) => a.id))}
        >
          {#if busyUpdating}
            Updating…
          {:else}
            Update {updatable.length === 1 ? '1 addon' : `all ${String(updatable.length)}`}
          {/if}
        </button>
      {/if}
      <button
        class="check"
        disabled={checking || busyUpdating || allVersions !== null}
        onclick={() => check()}
        aria-live="polite"
      >
        {#if checking}
          Checking for updates…
          <span class="spin" aria-hidden="true"><LoaderCircle size={14} /></span>
        {:else}
          {#if lastChecked === null}
            Not checked for updates yet
          {:else}
            Last checked for updates {describeCheckedOn(lastChecked)}
          {/if}
          <RefreshCw size={14} aria-hidden="true" />
        {/if}
      </button>
    </p>
    {#if toConfirm > 0 || toReview > 0}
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
            {#if waitingForYou.length > 0 && waitingForYou.length <= 3}
              Waiting for you:
              {#each waitingForYou as a, i (a.id)}
                <button
                  class="link"
                  onclick={() => {
                    openAddon(a.id)
                  }}
                >
                  {displayTitle(a)}
                </button>{i < waitingForYou.length - 1 ? ', ' : '.'}
              {/each}
            {:else if toReview > 0 && toReview <= 3}
              {toReview === 1 ? 'This one needs' : 'These need'} you to choose:
              {#each needALook as a, i (a.id)}
                <button
                  class="link"
                  onclick={() => {
                    openAddon(a.id)
                  }}
                >
                  {displayTitle(a)}
                </button>{i < needALook.length - 1 ? ', ' : '.'}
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
            disabled={saving !== null || checking}
            title={checking ? 'Available when the check finishes' : undefined}
            onclick={confirmAll}
          >
            Confirm {toConfirm === 1 ? 'it' : `all ${String(toConfirm)}`}
          </button>
        {/if}
      </div>
    {/if}
    {#if linkError}<p class="error" role="alert">{linkError}</p>{/if}
    {#if ignoreError}<p class="error" role="alert">{ignoreError}</p>{/if}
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
        {#each filtered as a (a.id)}
          {@const r = reviews[a.id]}
          {@const links = pageLinks(a, r)}
          {@const target = rollbacks[a.id]}
          <li class:ignored={a.ignored}>
            <details ontoggle={revealDetails} data-addon={a.id}>
              <summary class="row">
                {#if checking && waiting[a.id]}
                  <span class="spin row-spin" title="Checking…">
                    <LoaderCircle size={18} aria-label="Checking" />
                  </span>
                {:else if updating[a.id]}
                  <span class="spin row-spin" title={progressText(updating[a.id])}>
                    <LoaderCircle size={18} aria-label="Updating" />
                  </span>
                {:else}
                  <StatusIcon status={rowStatus(a, r)} />
                {/if}
                <span class="title">
                  <span class="disclosure" aria-hidden="true"><ChevronRight size={14} /></span>
                  <span class="name">{displayTitle(a)}</span>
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
                  {#if updating[a.id]}
                    <span class="tag" aria-live="polite">{progressText(updating[a.id])}</span>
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
              <div class="detail">
                {#if a.author}<p><span class="muted">By</span> {a.author}</p>{/if}
                {#if a.notes}<p class="muted">{a.notes}</p>{/if}
                {#if links.length || a.sourceIds.curseforge}
                  <div class="links">
                    {#each links as link (link.url)}
                      <button onclick={() => open(link.url)}>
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
                  <div class="origin">
                    <div class="origin-text">
                      <h3>Where it comes from</h3>
                      {#if r && r.proposals.length}
                        {@const shown = shownProposal(r)}
                        {#if shown}
                          <p class="hint">
                            {#if r.confirmed && proposalKey(r.confirmed) === proposalKey(shown)}
                              <strong>Confirmed.</strong>
                              {confirmedText[shown.confidence]}
                            {:else}
                              {confidenceText[shown.confidence]}
                            {/if}
                            {#if shown.withheld}
                              Its author doesn’t let other apps download it from {sourceName[
                                shown.source
                              ]}, so Addonium can’t update it from there.
                            {:else if !shown.sourceUsable}
                              {sourceName[shown.source]}
                              {offReason(shown.source)}, so Addonium can’t check or download its
                              updates from there. {needsKey(shown.source)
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
                            {off.map((s) => `${sourceName[s]} ${offReason(s)}`).join(' and ')}, so
                            {off.length === 1 ? 'it isn’t' : 'they aren’t'} suggested first.
                          </p>
                        {/if}
                        {#if r.noRelease.length && !r.confirmed}
                          {@const none = r.noRelease.map((s) => sourceName[s])}
                          <p class="muted hint">
                            {listed(none)}
                            {none.length === 1 ? 'has' : 'have'} no stable release of it for this game
                            version{r.preselected
                              ? `, so ${sourceName[r.preselected]} is suggested instead`
                              : ', so no source is suggested. You can still pick one, and follow its beta releases if it has them'}.
                          </p>
                        {/if}
                        {#if r.withheldAbove.length && r.preselected}
                          <p class="muted hint">
                            {r.withheldAbove.map((s) => sourceName[s]).join(' and ')}
                            {r.withheldAbove.length === 1 ? 'isn’t' : 'aren’t'} suggested first: the author
                            doesn’t let other apps download it there.
                          </p>
                        {:else if !r.preselected && r.proposals.every((p) => p.withheld)}
                          <p class="muted hint">
                            None of your sources can deliver it: its author only allows downloads on
                            the site itself.
                          </p>
                        {/if}
                      {:else if r?.confirmed}
                        <p class="hint">
                          <strong>Confirmed:</strong>
                          {sourceName[r.confirmed.source]}
                          <span class="muted">(project {r.confirmed.projectId})</span>.
                          <span class="muted">Check for updates to see its latest release.</span>
                        </p>
                      {:else if namedButOff(a).length}
                        {@const off = namedButOff(a)}
                        {@const keyed = off.filter((s) => needsKey(s)).length}
                        {@const fix =
                          keyed === 0
                            ? 'Turn it on'
                            : keyed === off.length
                              ? 'Add the key'
                              : 'Turn them on and add the key'}
                        <p class="hint">
                          Its files say it comes from {listed(
                            off.map((s) => `${sourceName[s]}, which ${offReason(s)}`),
                          )}.
                          {#if onOpenSources}
                            <button type="button" class="link" onclick={onOpenSources}>
                              {fix} in Settings → Sources
                            </button>, then check for updates.
                          {:else}
                            {fix} in Settings → Sources, then check for updates.
                          {/if}
                        </p>
                      {:else if checkedNow}
                        <p class="muted hint">
                          None of your sources has it. Searching for it by hand comes in a later
                          update.
                        </p>
                      {:else}
                        <p class="muted hint">
                          Check for updates (top right) to find where it comes from.
                        </p>
                      {/if}
                      {#if r?.update}
                        {@const u = r.update}
                        {@const when =
                          u.latest?.releasedMs != null ? ` (${date(u.latest.releasedMs)})` : ''}
                        <p class="hint">
                          {#if !u.latest}
                            {sourceName[u.source]} has no release for this game version on this addon’s
                            channel.
                          {:else if u.status === 'upToDate'}
                            Up to date with the latest {channelName[u.latest.channel]}release,
                            <strong>{u.latest.version}</strong>{when}.
                          {:else if u.status === 'updateAvailable'}
                            <span class="update">Update available:</span>
                            <strong>{u.latest.version}</strong>{when}.
                          {:else}
                            Latest {channelName[u.latest.channel]}release:
                            <strong>{u.latest.version}</strong>{when}. Addonium can’t tell whether
                            you have it.
                          {/if}
                          {#if u.latest?.withheld}
                            Its author doesn’t let other apps download it from {sourceName[
                              u.source
                            ]}.
                          {/if}
                        </p>
                      {:else if r?.confirmed && r.proposals.length}
                        <p class="muted hint">Check again to see its latest release.</p>
                      {/if}
                      {#if canUpdate(a, r) && r?.update?.latest}
                        {#if confirmingDrop[a.id]}
                          {@const gone = confirmingDrop[a.id] ?? []}
                          <div
                            class="overwrite"
                            role="alertdialog"
                            aria-label="Remove folders the new release doesn’t have?"
                          >
                            <p class="hint warn">
                              {r.update.latest.version} no longer includes {listed(gone)}. Updating
                              moves {gone.length === 1 ? 'it' : 'them'} to the Trash, where Finder’s
                              <strong>Put Back</strong> can restore {gone.length === 1
                                ? 'it'
                                : 'them'}. Your addon settings stay as they are.
                            </p>
                            <div class="actions">
                              <button
                                class="primary"
                                disabled={busyUpdating || checking}
                                onclick={() =>
                                  runUpdates(
                                    [a.id],
                                    r.local.kind === 'modifiedLocally' ? [a.id] : [],
                                    [a.id],
                                  )}
                              >
                                Update and move to Trash
                              </button>
                              <button
                                onclick={() => {
                                  confirmingDrop = Object.fromEntries(
                                    Object.entries(confirmingDrop).filter(([k]) => k !== a.id),
                                  )
                                }}
                              >
                                Cancel
                              </button>
                            </div>
                          </div>
                        {:else if confirmingOverwrite === a.id}
                          <div
                            class="overwrite"
                            role="alertdialog"
                            aria-label="Replace local changes?"
                          >
                            <p class="hint warn">
                              {replaceable(r) ? 'Replacing' : 'Updating'} puts
                              {r.update.latest.version} in place of the files you changed. Your addon
                              settings stay as they are.
                            </p>
                            <div class="actions">
                              <button
                                class="primary"
                                disabled={busyUpdating || checking}
                                onclick={() => runUpdates([a.id], [a.id])}
                              >
                                {replaceable(r) ? 'Replace' : 'Replace and update'}
                              </button>
                              <button onclick={() => (confirmingOverwrite = null)}>Cancel</button>
                            </div>
                          </div>
                        {:else}
                          <div class="actions">
                            <button
                              class="primary"
                              disabled={busyUpdating || checking}
                              onclick={() => {
                                updateOne(a)
                              }}
                            >
                              {updating[a.id]
                                ? progressText(updating[a.id])
                                : replaceable(r)
                                  ? `Replace with ${r.update.latest.version}…`
                                  : `Update to ${r.update.latest.version}`}
                            </button>
                          </div>
                        {/if}
                      {/if}
                      {#if r?.local.kind === 'modifiedLocally'}
                        <p class="hint warn">
                          These files don’t match any release on your sources: they were edited, or
                          come from somewhere else. Addonium won’t replace them without asking you.
                        </p>
                      {/if}
                    </div>
                    {#if r && r.proposals.length}
                      {@const shown = shownProposal(r)}
                      <div class="pick">
                        <label>
                          <span class="visually-hidden">Source</span>
                          <select
                            value={shown ? proposalKey(shown) : ''}
                            disabled={saving !== null}
                            onchange={(e) => (picked[a.id] = e.currentTarget.value)}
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
                                    : needsKey(p.source)
                                      ? ' (needs a key)'
                                      : ' (turned off)'}
                              </option>
                            {/each}
                          </select>
                        </label>
                        {#if shown && !(r.confirmed && proposalKey(r.confirmed) === proposalKey(shown))}
                          <button
                            class="primary"
                            disabled={saving !== null || checking}
                            onclick={() => confirm(a.id, shown)}
                          >
                            {r.confirmed ? 'Use this source' : 'Confirm'}
                          </button>
                        {/if}
                        {#if r.confirmed}
                          <button
                            disabled={saving !== null || checking}
                            onclick={() => forget(a.id)}
                          >
                            Forget
                          </button>
                        {/if}
                      </div>
                    {:else if r?.confirmed}
                      <div class="pick">
                        <button disabled={saving !== null || checking} onclick={() => forget(a.id)}>
                          Forget
                        </button>
                      </div>
                    {/if}
                  </div>
                {/if}
                {#if a.ambiguousWith.length}
                  <p class="muted">
                    Might belong with {a.ambiguousWith.join(' or ')}; Addonium will know once it's
                    matched to its source.
                  </p>
                {/if}
                {#if !a.ignored && r?.confirmed}
                  {@const c = r.confirmed}
                  <div class="updates">
                    <h3>Updates</h3>
                    {#if hasChannels[c.source]}
                      <label class="channel">
                        Get
                        <select
                          value={c.channel}
                          disabled={saving !== null || checking || busyUpdating}
                          onchange={(e) =>
                            setChannel(a.id, e.currentTarget.value as ReleaseChannel)}
                        >
                          {#each ['stable', 'beta', 'alpha'] as const as ch (ch)}
                            <option value={ch}>{channelText[ch]}</option>
                          {/each}
                        </select>
                      </label>
                      {#if c.channel !== 'stable'}
                        <p class="muted hint">
                          Test versions can have bugs. Switch back to stable releases any time; the
                          next stable release then replaces the test version.
                        </p>
                      {/if}
                    {/if}
                    <label class="ignore">
                      <input
                        type="checkbox"
                        checked={a.pinned}
                        disabled={busyUpdating}
                        onchange={(e) => setPinned(a.id, e.currentTarget.checked)}
                      />
                      Pin at {a.version ?? 'this version'}
                    </label>
                    <p class="muted hint">
                      Addonium keeps this version and won’t update it, not even with Update all.
                    </p>
                  </div>
                {/if}
                <label class="ignore">
                  <input
                    type="checkbox"
                    checked={a.ignored}
                    onchange={(e) => setIgnored(a.id, e.currentTarget.checked)}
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
                  {@const back = target.previousVersion}
                  {@const gone = rollbackGone[rollbackKey(target)]}
                  <div class="rollback">
                    {#if rollbackDrop[a.id]}
                      {@const dropped = rollbackDrop[a.id] ?? []}
                      {@const them = dropped.length === 1 ? 'it' : 'them'}
                      <div
                        role="alertdialog"
                        aria-label="Remove folders the earlier release doesn’t have?"
                      >
                        <p class="hint warn">
                          {back} doesn’t include {listed(dropped)}. Rolling back moves {them} to the Trash,
                          where Finder’s <strong>Put Back</strong> can restore {them}. Your addon
                          settings stay as they are.
                        </p>
                        <div class="actions">
                          <button
                            class="primary"
                            disabled={busyUpdating || checking || removing !== null}
                            onclick={() => rollBack(a, target, true)}
                          >
                            Roll back and move to Trash
                          </button>
                          <button
                            onclick={() => {
                              rollbackDrop = Object.fromEntries(
                                Object.entries(rollbackDrop).filter(([k]) => k !== a.id),
                              )
                            }}
                          >
                            Cancel
                          </button>
                        </div>
                      </div>
                    {:else if confirmingRollback === a.id}
                      <div role="alertdialog" aria-label={`Roll back to ${back}?`}>
                        <p class="hint">
                          Roll back to {back}? Addonium downloads it again from {sourceName[
                            target.source
                          ]} and replaces the files of {target.version}{r?.local.kind ===
                          'modifiedLocally'
                            ? ', including the ones you changed'
                            : ''}. Your addon settings stay as they are.
                        </p>
                        <div class="actions">
                          <button
                            class="primary"
                            disabled={busyUpdating || checking || removing !== null}
                            onclick={() => rollBack(a, target)}
                          >
                            Roll back
                          </button>
                          <button onclick={() => (confirmingRollback = null)}>Cancel</button>
                        </div>
                      </div>
                    {:else}
                      <div class="actions">
                        <button
                          disabled={busyUpdating ||
                            checking ||
                            removing !== null ||
                            !!updating[a.id] ||
                            gone !== undefined}
                          onclick={() => (confirmingRollback = a.id)}
                        >
                          {updating[a.id] ? progressText(updating[a.id]) : `Roll back to ${back}`}
                        </button>
                      </div>
                      {#if gone}
                        <p class="muted hint">
                          {sourceName[target.source]} no longer offers {back}, so Addonium can’t
                          roll back to it.
                        </p>
                      {/if}
                    {/if}
                  </div>
                {/if}
                <div class="remove">
                  {#if confirmingRemove === a.id}
                    <div role="alertdialog" aria-label={`Remove ${displayTitle(a)}?`}>
                      <p class="hint">
                        Move {displayTitle(a)} to the Trash?
                        {a.folders.length === 1
                          ? 'Its folder goes'
                          : `Its ${String(a.folders.length)} folders go`} to the Trash, where Finder’s
                        <strong>Put Back</strong> can restore {a.folders.length === 1
                          ? 'it'
                          : 'them'}. Your addon settings stay as they are.
                      </p>
                      <div class="actions">
                        <button
                          class="danger"
                          disabled={removing !== null || busyUpdating || checking}
                          onclick={() => remove(a)}
                        >
                          {removing === a.id ? 'Moving to the Trash…' : 'Move to Trash'}
                        </button>
                        <button
                          disabled={removing !== null}
                          onclick={() => (confirmingRemove = null)}
                        >
                          Cancel
                        </button>
                      </div>
                    </div>
                  {:else}
                    <div class="actions">
                      <button
                        disabled={removing !== null || busyUpdating || checking || !!updating[a.id]}
                        onclick={() => (confirmingRemove = a.id)}
                      >
                        Remove…
                      </button>
                    </div>
                  {/if}
                </div>
                {#if showAdvanced}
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
            </details>
          </li>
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

<style>
  .toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px;
    margin: 24px 0 12px;
  }

  .all-versions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .switcher .count {
    min-width: 18px;
    padding: 0 5px;
    border-radius: 9px;
    background: var(--accent);
    color: white;
    font-size: 11px;
    font-weight: 600;
    line-height: 18px;
    text-align: center;
  }

  .switcher {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .switcher button {
    display: flex;
    align-items: center;
    gap: 8px;
    font: inherit;
    padding: 5px 12px 5px 6px;
    border-radius: 999px;
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--fg);
    cursor: pointer;
  }

  .switcher button.selected {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 12%, var(--surface));
    color: var(--accent);
    font-weight: 600;
  }

  .search {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--muted);
  }

  .search input {
    border: 0;
    outline: none;
    background: transparent;
    font: inherit;
    color: var(--fg);
    width: 180px;
  }

  .status-line {
    display: flex;
    gap: 4px;
    font-size: 13px;
    margin: 8px 0;
  }

  .status-line {
    align-items: center;
  }

  /* The right end of the line checks this game version's addons (#20). */
  .check {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font: inherit;
    color: var(--muted);
    background: none;
    border: 0;
    padding: 2px 4px;
    border-radius: 6px;
    cursor: pointer;
  }

  .check:hover:not(:disabled) {
    color: var(--fg);
    background: color-mix(in srgb, var(--fg) 6%, transparent);
  }

  .check:disabled {
    cursor: progress;
  }

  .row-spin {
    justify-self: center;
    color: var(--muted);
  }

  .spin {
    display: inline-flex;
    animation: spin 0.9s linear infinite;
  }

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .spin {
      animation-duration: 2.4s;
    }
  }

  /* Text on the left, the source controls on the right; they stack when the pane is narrow. */
  .origin {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    justify-content: space-between;
    gap: 8px 24px;
    margin: 12px 0 4px;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: 8px;
  }

  .origin-text {
    flex: 1 1 320px;
    min-width: 0;
  }

  .origin-text > :first-child + .hint {
    margin-top: 0;
  }

  /* Update all sits at the right end of the line, before the check button. */
  .update-all {
    margin-left: auto;
  }

  .update-all + .check {
    margin-left: 12px;
  }

  .update-all,
  .actions button {
    flex: none;
    font: inherit;
    font-size: 12px;
    padding: 4px 12px;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: none;
    color: inherit;
    cursor: pointer;
  }

  .update-all,
  .actions button.primary {
    font-weight: 600;
    border-color: var(--accent);
    background: var(--accent);
    color: white;
  }

  .update-all:disabled,
  .actions button:disabled {
    opacity: 0.6;
    cursor: default;
  }

  .actions {
    display: flex;
    gap: 8px;
    margin-top: 8px;
  }

  .rollback,
  .remove {
    margin: 4px 0 8px;
  }

  .rollback .hint,
  .remove .hint {
    margin: 6px 0 0;
    font-size: 12px;
  }

  .actions button.danger {
    font-weight: 600;
    border-color: #d93025;
    background: #d93025;
    color: white;
  }

  .origin .update {
    color: #b9770e;
    font-weight: 600;
  }

  .confirm-banner {
    display: flex;
    align-items: center;
    gap: 12px;
    margin: 0 0 10px;
    padding: 10px 12px;
    border: 1px solid color-mix(in srgb, var(--accent) 45%, transparent);
    border-radius: 8px;
    background: color-mix(in srgb, var(--accent) 9%, transparent);
    font-size: 13px;
  }

  .confirm-banner > :global(svg) {
    flex: none;
    color: var(--accent);
  }

  .banner-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    flex: 1;
    min-width: 0;
  }

  .banner-text span {
    color: var(--muted);
  }

  .banner-text button.link,
  .origin-text button.link {
    padding: 0;
    border: 0;
    background: none;
    color: var(--accent);
    font: inherit;
    text-decoration: underline;
    cursor: pointer;
  }

  .confirm-banner button {
    flex: none;
    font: inherit;
    font-weight: 600;
    padding: 6px 14px;
    border-radius: 7px;
    border: 1px solid var(--accent);
    background: var(--accent);
    color: white;
    cursor: pointer;
  }

  .confirm-banner button:disabled {
    opacity: 0.6;
    cursor: default;
  }

  .origin h3,
  .updates h3 {
    margin: 0 0 6px;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .pick {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }

  .pick select,
  .pick button {
    font: inherit;
    padding: 4px 10px;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--fg);
  }

  .pick select {
    max-width: 100%;
  }

  .pick button {
    cursor: pointer;
  }

  .pick button.primary {
    border-color: var(--accent);
    background: var(--accent);
    color: white;
    font-weight: 600;
  }

  .origin .hint {
    margin: 6px 0 0;
    font-size: 12px;
  }

  .hint.warn,
  .tag.warn {
    color: #b9770e;
  }

  .tag.warn {
    background: color-mix(in srgb, #b9770e 14%, transparent);
  }

  .pill.pending {
    background: transparent;
    border: 1px dashed color-mix(in srgb, var(--accent) 60%, transparent);
  }

  /* The list scrolls inside the pane, its column header staying in view; the game tabs and
     the line above stay put (#119). */
  .list {
    flex: 1 1 auto;
    min-height: 120px;
    border-radius: 10px;
    border: 1px solid var(--border);
    background: var(--surface);
    overflow: auto;
  }

  .list ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .list li {
    border-top: 1px solid var(--border);
  }

  /* The sticky header draws the line above the first row. */
  .list li:first-child {
    border-top: 0;
  }

  .row {
    display: grid;
    grid-template-columns: 22px minmax(0, 1fr) 110px 130px 130px 110px;
    align-items: center;
    gap: 12px;
    padding: 10px 14px;
  }

  .row.head {
    position: sticky;
    top: 0;
    z-index: 1;
    background: var(--surface);
    border-bottom: 1px solid var(--border);
    padding-block: 8px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--muted);
  }

  summary.row {
    cursor: pointer;
    list-style: none;
  }

  summary.row::-webkit-details-marker {
    display: none;
  }

  /* A chevron before the name turns down when the row is open; the open row is tinted. */
  .disclosure {
    display: inline-flex;
    vertical-align: -2px;
    margin-right: 4px;
    color: var(--muted);
    transition: transform 120ms ease-out;
  }

  details[open] .disclosure {
    transform: rotate(90deg);
  }

  details[open] > summary {
    background: color-mix(in srgb, var(--accent) 7%, transparent);
  }

  @media (prefers-reduced-motion: reduce) {
    .disclosure {
      transition: none;
    }
  }

  /* Ignored addons stay listed, dimmed (#117). */
  li.ignored summary {
    opacity: 0.55;
  }

  .tag {
    flex-shrink: 0;
    white-space: nowrap;
    margin-left: 6px;
    padding: 1px 6px;
    border-radius: 6px;
    font-size: 11px;
    font-weight: 500;
    background: color-mix(in srgb, var(--fg) 10%, transparent);
    color: var(--muted);
  }

  .ignore {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 10px;
    font-weight: 500;
  }

  .updates {
    margin-top: 10px;
  }

  .updates .hint {
    margin: 2px 0 6px;
    font-size: 12px;
  }

  .channel {
    display: flex;
    align-items: center;
    gap: 8px;
    font-weight: 500;
  }

  .detail > .hint {
    margin: 2px 0 8px;
    font-size: 12px;
  }

  /* The name gives way to the tags, which stay whole (#247). */
  .title {
    display: flex;
    align-items: center;
    min-width: 0;
    font-weight: 600;
    white-space: nowrap;
  }

  .title .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .cell {
    color: var(--muted);
    font-size: 13px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .pill {
    font-size: 11px;
    font-weight: 600;
    padding: 2px 8px;
    border-radius: 999px;
    color: var(--accent);
    background: color-mix(in srgb, var(--accent) 14%, transparent);
  }

  .detail {
    padding: 0 14px 16px 48px;
    font-size: 13px;
  }

  .detail p {
    margin: 0 0 8px;
  }

  .links {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin: 4px 0 12px;
  }

  .links button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font: inherit;
    padding: 5px 12px;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--fg);
    cursor: pointer;
  }

  .links .hint {
    font-size: 12px;
  }

  table {
    border-collapse: collapse;
  }

  caption {
    text-align: left;
    font-size: 12px;
    padding-bottom: 4px;
  }

  th {
    text-align: left;
    font-weight: 600;
    color: var(--muted);
    padding: 4px 16px 4px 0;
  }

  td {
    padding: 3px 16px 3px 0;
  }

  .mono {
    font-family: ui-monospace, monospace;
    font-size: 12px;
  }

  .error {
    color: #c0392b;
  }

  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
