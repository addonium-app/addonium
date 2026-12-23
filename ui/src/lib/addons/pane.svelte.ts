// The Addons pane's state and actions, shared with its components through context.
import { getContext, setContext, tick } from 'svelte'
import {
  addonReviews,
  addonScan,
  addonsLastChecked,
  checkAddons,
  confirmAddonSource,
  confirmAllAddonSources,
  forgetAddonSource,
  launcherGames,
  openSourceLink,
  preferences,
  removeAddon,
  rollBackAddon,
  rollbackTargets,
  setAddonChannel,
  setAddonIgnored,
  setAddonPinned,
  sourceSetup,
  updateAddons,
  updateAllGameVersions,
  type AddonReview,
  type AddonScan,
  type AllVersionsProgress,
  type GameVersion,
  type InstalledAddon,
  type InstalledRelease,
  type Proposal,
  type ReleaseChannel,
  type Source,
  type SourceState,
} from '../api'
import { toast } from '../toast.svelte'
import {
  bulkReady,
  canUpdate,
  matchedProject,
  outcome,
  proposalKey,
  rowStatus,
  toLookAt,
} from './review'
import { listed, plural, sourceName, type RowProgress } from './text'

/**
 * Whether this app session already decided on the startup check (#235), so reopening the pane
 * or switching game versions doesn't check again.
 */
let startupCheckDecided = false

/** What the pane's parent provides: the selected game version, which it binds, and links out. */
export interface PaneHost {
  selected(): string | null
  select(folder: string | null): void
  /** Opens Settings on the Sources tab, when the parent offers it. */
  openSources(): (() => void) | undefined
}

export class AddonsPaneState {
  readonly #host: PaneHost

  constructor(host: PaneHost) {
    this.#host = host
  }

  /** Selected game version folder; the Launcher sets it when linking here. */
  get selected(): string | null {
    return this.#host.selected()
  }

  set selected(folder: string | null) {
    this.#host.select(folder)
  }

  /** Opens Settings on the Sources tab, if the parent offers it. */
  get onOpenSources(): (() => void) | undefined {
    return this.#host.openSources()
  }

  /** Which list the pane shows: the installed addons, or finding new ones (#253). */
  view = $state<'installed' | 'find'>('installed')

  games = $state<GameVersion[] | null>(null)
  scan = $state<AddonScan | null>(null)
  /** When this game version's addons were last checked for updates (ms), if ever. */
  lastChecked = $state<number | null>(null)
  /** Folder-level detail is for troubleshooting; most players don't need it (#118). */
  showAdvanced = $state(false)
  ignoreError = $state<string | null>(null)
  error = $state<string | null>(null)
  linkError = $state<string | null>(null)
  query = $state('')

  readonly ignoredCount = $derived((this.scan?.addons ?? []).filter((a) => a.ignored).length)

  /** What matching found per addon (by main folder): this session's check and confirmations. */
  reviews = $state<Record<string, AddonReview>>({})
  /** Whether this game version was checked this session, so an empty review means "not found". */
  checkedNow = $state(false)
  checking = $state(false)
  /** Rows the running check hasn't finished with yet. */
  waiting = $state<Record<string, true>>({})
  /** An addon whose source is being confirmed or forgotten. */
  saving = $state<string | null>(null)
  /** The proposal picked in each addon's source menu (`source:projectId`), when changed. */
  picked = $state<Record<string, string>>({})

  setReviews(list: AddonReview[]) {
    this.reviews = Object.fromEntries(list.map((r) => [r.addon, r]))
  }

  /**
   * The proposal the source menu shows: the user's pick, else the confirmed one, else the
   * preselected one. When projects are contested and nothing is preselected, none: the user picks.
   */
  shownProposal(r: AddonReview): Proposal | undefined {
    const key = this.picked[r.addon] ?? (r.confirmed ? proposalKey(r.confirmed) : null)
    return (
      r.proposals.find((p) => proposalKey(p) === key) ??
      r.proposals.find((p) => p.source === r.preselected) ??
      (r.contested.length ? undefined : r.proposals[0])
    )
  }

  readonly toConfirm = $derived(
    (this.scan?.addons ?? []).filter((a) => {
      const r = this.reviews[a.id]
      return !a.ignored && r !== undefined && bulkReady(r)
    }).length,
  )

  /** Addons the banner is about (sure matches, then ones to look at), named when there are few. */
  readonly waitingForYou = $derived(
    (this.scan?.addons ?? []).filter((a) => {
      const r = this.reviews[a.id]
      return !a.ignored && r !== undefined && (bulkReady(r) || toLookAt(r))
    }),
  )

  /** Opens an addon's row (its details scroll into view). */
  openAddon(id: string) {
    const row = document.querySelector<HTMLDetailsElement>(
      `details[data-addon="${CSS.escape(id)}"]`,
    )
    if (row) row.open = true
  }

  /** Addons whose source the user has to choose (dashed source); named in the banner (#247). */
  readonly needALook = $derived(
    (this.scan?.addons ?? []).filter((a) => {
      const r = this.reviews[a.id]
      return !a.ignored && r !== undefined && toLookAt(r)
    }),
  )
  readonly toReview = $derived(this.needALook.length)

  displayTitle(a: InstalledAddon): string {
    return matchedProject(this.reviews[a.id])?.name ?? a.title
  }

  readonly updateCount = $derived(
    (this.scan?.addons ?? []).filter((a) => rowStatus(a, this.reviews[a.id]) === 'updateAvailable')
      .length,
  )

  /**
   * What "Update all" updates: everything updatable except locally modified addons (mirrors
   * `AddonReview::updatable_in_bulk`, which "Update all game versions" uses).
   */
  readonly updatable = $derived(
    (this.scan?.addons ?? []).filter(
      (a) =>
        canUpdate(a, this.reviews[a.id]) && this.reviews[a.id]?.local.kind !== 'modifiedLocally',
    ),
  )

  /** "Update all game versions": where it got to, while it runs. */
  allVersions = $state<AllVersionsProgress | { kind: 'starting' } | null>(null)

  allVersionsText(p: AllVersionsProgress | { kind: 'starting' }): string {
    if (p.kind === 'starting') return 'Starting…'
    const label = this.games?.find((g) => g.folder === p.folder)?.label ?? p.folder
    return p.kind === 'checking'
      ? `Checking ${label}…`
      : `Updating ${plural(p.count, 'addon')} in ${label}…`
  }

  async updateEverywhere() {
    if (this.allVersions || this.checking || this.busyUpdating) return
    this.allVersions = { kind: 'starting' }
    try {
      const results = await updateAllGameVersions((p) => (this.allVersions = p))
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
      const folder = this.selected
      if (folder && results.some((r) => r.folder === folder)) {
        const [fresh, list, at] = await Promise.all([
          addonScan(folder),
          addonReviews(folder),
          addonsLastChecked(folder),
        ])
        if (this.selected !== folder) return
        this.scan = fresh
        this.setReviews(list)
        this.lastChecked = at
        this.checkedNow = true
        await this.loadRollbacks(folder)
      }
    } catch (e) {
      toast(typeof e === 'string' ? e : 'Couldn’t update the game versions. Try again.', 'error')
    } finally {
      this.allVersions = null
    }
  }

  /** Rows being updated, by main folder, with how far they got. */
  updating = $state<Record<string, RowProgress>>({})
  readonly busyUpdating = $derived(Object.keys(this.updating).length > 0)
  /** The locally modified addon whose "replace my changes?" question is showing. */
  confirmingOverwrite = $state<string | null>(null)
  /** Folders each addon's new release no longer has, while the user decides (#171). */
  confirmingDrop = $state<Record<string, string[]>>({})

  /** Updates addons (by main folder); `overwrite` are modified ones the user agreed to replace. */
  async runUpdates(addons: string[], overwrite: string[] = [], removeDropped: string[] = []) {
    const folder = this.selected
    if (!folder || addons.length === 0 || this.busyUpdating || this.checking || this.allVersions)
      return
    this.confirmingOverwrite = null
    this.confirmingDrop = Object.fromEntries(
      Object.entries(this.confirmingDrop).filter(([k]) => !addons.includes(k)),
    )
    this.updating = Object.fromEntries(addons.map((a) => [a, { kind: 'queued' as const }]))
    try {
      const batch = await updateAddons(folder, addons, overwrite, removeDropped, (p) => {
        if (this.selected !== folder) return
        if (p.kind === 'updated' || p.kind === 'failed') {
          this.updating = Object.fromEntries(
            Object.entries(this.updating).filter(([k]) => k !== p.addon),
          )
        } else {
          this.updating[p.addon] = p
        }
      })
      if (this.selected !== folder) return
      const [fresh, list] = await Promise.all([addonScan(folder), addonReviews(folder)])
      if (this.selected !== folder) return
      this.scan = fresh
      this.setReviews(list)
      await this.loadRollbacks(folder)
      // Replacing changed files (#234) is said as such, not as an update (#247).
      const replaced = batch.updated.filter((a) => overwrite.includes(a))
      const plainCount = batch.updated.length - replaced.length
      const titles = replaced.map((id) => {
        const a = fresh.addons.find((x) => x.id === id)
        return a ? this.displayTitle(a) : id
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
        const a = this.scan.addons.find((x) => x.id === f.addon)
        const name = a ? this.displayTitle(a) : f.addon
        if (f.wouldRemove.length > 0) {
          // Not an error: the user decides in the addon's details.
          this.confirmingDrop[f.addon] = f.wouldRemove
          toast(
            `${name}: the new release no longer includes ${listed(f.wouldRemove)}. Open ${name} to choose what to do.`,
            'error',
          )
        } else {
          // Found changed since Addonium installed it, just now (#215): ask, as for any
          // locally modified addon.
          if (addons.length === 1 && this.reviews[f.addon]?.local.kind === 'modifiedLocally') {
            this.confirmingOverwrite = f.addon
          }
          const unchanged = /nothing was changed/i.test(f.message) ? '' : ' Nothing was changed.'
          toast(`Couldn’t update ${name}: ${f.message}.${unchanged}`, 'error')
        }
      }
    } catch (e) {
      toast(typeof e === 'string' ? e : 'Couldn’t update the addons. Nothing was changed.', 'error')
    } finally {
      this.updating = {}
    }
  }

  /** The addon whose "move to the Trash?" question is showing, and the one being removed. */
  confirmingRemove = $state<string | null>(null)
  removing = $state<string | null>(null)

  async remove(a: InstalledAddon) {
    const folder = this.selected
    if (!folder || this.removing || this.busyUpdating || this.checking) return
    this.removing = a.id
    try {
      await removeAddon(folder, a.id)
      if (this.selected !== folder) return
      const [fresh, list] = await Promise.all([addonScan(folder), addonReviews(folder)])
      if (this.selected !== folder) return
      this.scan = fresh
      this.setReviews(list)
      void this.loadRollbacks(folder)
      toast(`Moved ${this.displayTitle(a)} to the Trash.`)
    } catch (e) {
      toast(
        `Couldn’t remove ${this.displayTitle(a)}: ${typeof e === 'string' ? e : 'something went wrong'}.`,
        'error',
      )
    } finally {
      this.removing = null
      this.confirmingRemove = null
    }
  }

  updateOne(a: InstalledAddon) {
    if (this.reviews[a.id]?.local.kind === 'modifiedLocally') {
      this.confirmingOverwrite = a.id
      return
    }
    void this.runUpdates([a.id])
  }

  /** Addons that can be rolled back (by main folder): Addonium installed a release before this one. */
  rollbacks = $state<Record<string, InstalledRelease>>({})
  /** The addon whose "roll back?" question is showing. */
  confirmingRollback = $state<string | null>(null)
  /** Folders the earlier release doesn't have, while the user decides (as for updates, #171). */
  rollbackDrop = $state<Record<string, string[]>>({})
  /** Earlier releases the source no longer offers, found when rolling back failed this session. */
  rollbackGone = $state<Record<string, string>>({})

  async loadRollbacks(folder: string) {
    try {
      const list = await rollbackTargets(folder)
      if (this.selected === folder) {
        this.rollbacks = Object.fromEntries(list.map((t) => [t.addon, t]))
      }
    } catch {
      // No rollback offered; the rest of the pane still works.
      if (this.selected === folder) this.rollbacks = {}
    }
  }

  /** Rolls one addon back to the release Addonium installed before; the user confirmed. */
  async rollBack(a: InstalledAddon, target: InstalledRelease, removeDropped = false) {
    const folder = this.selected
    const version = target.previousVersion
    if (!folder || !version || this.busyUpdating || this.checking || this.removing) return
    this.confirmingRollback = null
    this.rollbackDrop = Object.fromEntries(
      Object.entries(this.rollbackDrop).filter(([k]) => k !== a.id),
    )
    const overwrite = this.reviews[a.id]?.local.kind === 'modifiedLocally'
    this.updating = { [a.id]: { kind: 'queued' } }
    try {
      const batch = await rollBackAddon(folder, a.id, overwrite, removeDropped, (p) => {
        if (this.selected !== folder) return
        if (p.kind !== 'updated' && p.kind !== 'failed') this.updating[p.addon] = p
      })
      if (this.selected !== folder) return
      const [fresh, list] = await Promise.all([addonScan(folder), addonReviews(folder)])
      if (this.selected !== folder) return
      this.scan = fresh
      this.setReviews(list)
      await this.loadRollbacks(folder)
      if (batch.updated.length > 0) toast(`Rolled ${this.displayTitle(a)} back to ${version}.`)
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
          this.rollbackDrop[a.id] = f.wouldRemove
          continue
        }
        if (/no longer offers/i.test(f.message)) {
          this.rollbackGone[rollbackKey(target)] = f.message
        }
        const unchanged = /nothing was changed/i.test(f.message) ? '' : ' Nothing was changed.'
        toast(`Couldn’t roll back ${this.displayTitle(a)}: ${f.message}.${unchanged}`, 'error')
      }
    } catch (e) {
      toast(
        `Couldn’t roll back ${this.displayTitle(a)}: ${typeof e === 'string' ? e : 'something went wrong'}. Nothing was changed.`,
        'error',
      )
    } finally {
      this.updating = {}
    }
  }

  /**
   * Checks the selected game version's addons; the user clicked the check button. `quiet`: the
   * check at startup (#235), which shows its results like any other but no error messages; the
   * rows and "last checked" say what's known.
   */
  async check(quiet = false) {
    const folder = this.selected
    if (!folder || this.checking || this.allVersions) return
    this.checking = true
    this.waiting = Object.fromEntries(
      (this.scan?.addons ?? []).filter((a) => !a.ignored).map((a) => [a.id, true] as const),
    )
    try {
      const result = await checkAddons(folder, ({ review, pending }) => {
        if (this.selected !== folder) return
        this.reviews[review.addon] = review
        if (!pending) {
          this.waiting = Object.fromEntries(
            Object.entries(this.waiting).filter(([k]) => k !== review.addon),
          )
        }
      })
      const list = await addonReviews(folder)
      // Addons found to ship in one download are one addon from now on (#159).
      const regrouped = result.regrouped ? await addonScan(folder) : null
      if (this.selected !== folder) return
      if (regrouped) this.scan = regrouped
      this.lastChecked = result.checkedMs
      this.checkedNow = true
      this.picked = {}
      this.setReviews(list)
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
      if (!quiet) {
        toast(typeof e === 'string' ? e : 'Couldn’t check the addons. Try again.', 'error')
      }
    } finally {
      this.checking = false
      this.waiting = {}
    }
  }

  /** The "check when Addonium starts" setting, once read (#235); null until then. */
  checkOnStart = $state<boolean | null>(null)
  /** The game versions the startup check covers (#254); empty: the one shown first. */
  startupFolders: string[] = []
  /** Updates the startup check found in game versions other than the one shown, by folder. */
  elsewhere = $state<Record<string, number>>({})
  /** Whether the sources' settings were read (or couldn't be). */
  sourcesRead = $state(false)
  /** The game version whose reviews were read (or couldn't be). */
  reviewsReadFor = $state<string | null>(null)

  /**
   * Once per app session, when the setting is on: check the game versions the user chose (the
   * one shown at startup unless they chose others, #254), as the check button does. Only once
   * the shown one's addons and reviews are read, only game versions with a confirmed addon, and
   * only if a source can be used, so a fresh setup sends nothing by itself (hard rule 8). Run
   * from an effect, which reruns it as what it reads changes.
   */
  maybeCheckOnStart() {
    if (startupCheckDecided || this.checkOnStart === null || !this.sourcesRead) return
    const folder = this.selected
    if (
      !folder ||
      !this.scan ||
      !this.games ||
      this.reviewsReadFor !== folder ||
      this.checking ||
      this.allVersions
    )
      return
    startupCheckDecided = true
    const usable = this.sourceStates.some(
      (s) => s.enabled && s.available && (s.key !== 'required' || s.hasKey),
    )
    if (!this.checkOnStart || !usable) return
    const known = this.games.map((g) => g.folder)
    const chosen = this.startupFolders.filter((f) => known.includes(f))
    void this.startupCheck(folder, chosen.length ? chosen : [folder])
  }

  /** The startup check: the shown game version as the check button does, then the others. */
  async startupCheck(shown: string, folders: string[]) {
    if (folders.includes(shown) && Object.values(this.reviews).some((r) => r.confirmed != null)) {
      await this.check(true)
    }
    for (const folder of folders.filter((f) => f !== shown)) {
      try {
        const list = await addonReviews(folder)
        if (!list.some((r) => r.confirmed != null)) continue
        const result = await checkAddons(folder)
        const updates = result.reviews.filter((r) => r.update?.status === 'updateAvailable').length
        // Opened meanwhile: its own list shows the results.
        if (updates > 0 && this.selected !== folder) {
          this.elsewhere = { ...this.elsewhere, [folder]: updates }
        }
      } catch {
        // Quiet, like the shown game version's startup check.
      }
    }
  }

  /** Selects a game version from its chip, clearing the updates the startup check counted. */
  selectGame(folder: string) {
    this.selected = folder
    this.elsewhere = Object.fromEntries(
      Object.entries(this.elsewhere).filter(([f]) => f !== folder),
    )
  }

  /** Saves a confirmation change; returns the updated reviews, or null if it failed. */
  async changeSource(
    addon: string,
    run: (folder: string) => Promise<AddonReview[]>,
  ): Promise<AddonReview[] | null> {
    const folder = this.selected
    if (!folder || this.saving) return null
    this.saving = addon
    try {
      const list = await run(folder)
      if (this.selected !== folder) return null
      this.picked = Object.fromEntries(Object.entries(this.picked).filter(([k]) => k !== addon))
      this.setReviews(list)
      // Rollback needs the confirmed source to be the one the earlier release came from.
      void this.loadRollbacks(folder)
      return list
    } catch (e) {
      toast(typeof e === 'string' ? e : 'Couldn’t save that change. Try again.', 'error')
      return null
    } finally {
      this.saving = null
    }
  }

  confirm(addon: string, p: Proposal) {
    return this.changeSource(addon, (folder) =>
      confirmAddonSource(folder, addon, p.source, p.projectId),
    )
  }

  forget(addon: string) {
    return this.changeSource(addon, (folder) => forgetAddonSource(folder, addon))
  }

  setChannel(addon: string, channel: ReleaseChannel) {
    return this.changeSource(addon, (folder) => setAddonChannel(folder, addon, channel))
  }

  async setPinned(id: string, pinned: boolean) {
    const folder = this.selected
    const addon = this.scan?.addons.find((a) => a.id === id)
    if (!folder || !addon) return
    addon.pinned = pinned
    try {
      await setAddonPinned(folder, id, pinned)
    } catch {
      addon.pinned = !pinned
      toast('Couldn’t save that change. Try again.', 'error')
    }
  }

  async confirmAll() {
    const confirmed = (list: AddonReview[]) => list.filter((r) => r.confirmed !== null).length
    const before = confirmed(Object.values(this.reviews))
    const list = await this.changeSource('*', confirmAllAddonSources)
    if (list) toast(`Confirmed ${plural(confirmed(list) - before, 'addon')}.`)
  }

  /** The sources' settings, to say why a proposal's source can't be used. */
  sourceStates = $state<SourceState[]>([])

  /** Whether a source that can't be used now is missing its key (else it's turned off). */
  needsKey(source: Source): boolean {
    const state = this.sourceStates.find((s) => s.source === source)
    return state?.key === 'required' && !state.hasKey
  }

  /** Why a proposal's source can't be used now, after its name. */
  offReason(source: Source): string {
    return this.needsKey(source) ? 'needs a key' : 'is turned off'
  }

  /** Whether a source is turned on and has the key it needs, as far as the UI knows. */
  usable(source: Source): boolean {
    const state = this.sourceStates.find((s) => s.source === source)
    return !!state && state.enabled && state.available && (state.key !== 'required' || state.hasKey)
  }

  /**
   * Sources whose project ID the addon's TOC declares but that can't be used now (#246): the
   * addon comes from there, so say so instead of "none of your sources has it". From the TOC
   * alone; nothing is sent to these sources.
   */
  namedButOff(a: InstalledAddon): Source[] {
    if (!this.sourcesRead || !this.sourceStates.length) return []
    const ids = a.sourceIds
    const named: Source[] = []
    if (ids.tukui) named.push('tukui')
    if (ids.curseforge) named.push('curseforge')
    if (ids.wago) named.push('wago')
    if (ids.wowinterface) named.push('wowinterface')
    return named.filter((s) => !this.usable(s))
  }

  /** Reads the sources' settings and the preferences; once, when the pane opens. */
  loadSettings() {
    sourceSetup()
      .then((states) => {
        this.sourceStates = states
      })
      .catch(() => {
        // The reasons fall back to "turned off".
      })
      .finally(() => {
        this.sourcesRead = true
      })
    preferences()
      .then((p) => {
        this.showAdvanced = p.showAdvancedAddonInfo
        this.startupFolders = p.startupCheckGameVersions
        this.checkOnStart = p.checkAddonsOnStart
      })
      .catch(() => {
        // Keep the simple view, and don't check by itself.
        this.checkOnStart = false
      })
  }

  /** Finds the game versions, selecting one if the parent's choice isn't among them. */
  async loadGames() {
    try {
      this.games = await launcherGames()
      const games = this.games
      if (!games.some((g) => g.folder === this.selected)) {
        this.selected = (games.find((g) => g.state === 'installed') ?? games[0])?.folder ?? null
      }
    } catch (e) {
      this.error = typeof e === 'string' ? e : 'Discovery failed.'
    }
  }

  async setIgnored(id: string, ignored: boolean) {
    const folder = this.selected
    const current = this.scan
    if (!folder || !current) return
    const addon = current.addons.find((a) => a.id === id)
    if (!addon) return
    addon.ignored = ignored
    this.ignoreError = null
    try {
      await setAddonIgnored(folder, id, ignored)
    } catch {
      addon.ignored = !ignored
      this.ignoreError = 'Couldn’t save that change. Try again.'
    }
  }

  readonly selectedGame = $derived(this.games?.find((g) => g.folder === this.selected) ?? null)

  readonly filtered = $derived.by(() => {
    const addons = this.scan?.addons ?? []
    const q = this.query.trim().toLowerCase()
    if (!q) return addons
    return addons.filter(
      (a) =>
        a.title.toLowerCase().includes(q) ||
        this.displayTitle(a).toLowerCase().includes(q) ||
        a.folders.some((f) => f.name.toLowerCase().includes(q)),
    )
  })

  readonly folderCount = $derived(
    (this.scan?.addons ?? []).reduce((n, a) => n + a.folders.length, 0) +
      (this.scan?.unloadable.length ?? 0),
  )

  /**
   * Loads a game version's addons, ignoring responses for an earlier selection. Run from an
   * effect on the selection; returns its cleanup.
   */
  load(folder: string): () => void {
    let current = true
    this.scan = null
    this.error = null
    this.lastChecked = null
    this.reviews = {}
    this.picked = {}
    this.rollbacks = {}
    this.confirmingRollback = null
    this.rollbackDrop = {}
    this.checkedNow = false
    void this.loadRollbacks(folder)
    addonReviews(folder)
      .then((list) => {
        if (!current) return
        this.setReviews(list)
        // Proposals only exist after a check this session.
        this.checkedNow = list.some((r) => r.proposals.length > 0)
      })
      .catch(() => {
        // Shown as not matched; a check fetches them again.
      })
      .finally(() => {
        if (current) this.reviewsReadFor = folder
      })
    addonsLastChecked(folder)
      .then((at) => {
        if (current) this.lastChecked = at
      })
      .catch(() => {
        // Unknown: shown as not checked.
      })
    addonScan(folder)
      .then((result) => {
        if (current) this.scan = result
      })
      .catch((e: unknown) => {
        if (current) this.error = typeof e === 'string' ? e : "Couldn't read the addons."
      })
    return () => {
      current = false
    }
  }

  /** Reads the selected game version's addons again, after something changed them (#253). */
  async refresh() {
    const folder = this.selected
    if (!folder) return
    const [fresh, list] = await Promise.all([addonScan(folder), addonReviews(folder)])
    if (this.selected !== folder) return
    this.scan = fresh
    this.setReviews(list)
    void this.loadRollbacks(folder)
  }

  /** Shows an installed addon: back to the list, its row opened. */
  async showInstalled(id: string) {
    this.view = 'installed'
    this.query = ''
    await tick()
    this.openAddon(id)
  }

  async open(url: string) {
    try {
      await openSourceLink(url)
      this.linkError = null
    } catch {
      this.linkError = "Couldn't open the link."
    }
  }
}

export const rollbackKey = (t: InstalledRelease) => `${t.addon}\n${t.previousReleaseId ?? ''}`

const KEY = Symbol('addons-pane')

/** Makes the pane's state available to its components; call during the pane's setup. */
export function providePane(pane: AddonsPaneState): AddonsPaneState {
  return setContext(KEY, pane)
}

/** The pane's state, from a component inside the Addons pane. */
export function usePane(): AddonsPaneState {
  return getContext<AddonsPaneState>(KEY)
}
