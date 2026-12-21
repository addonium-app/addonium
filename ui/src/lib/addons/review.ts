// What the Addons pane concludes from an addon's review; no state of its own.
import type {
  AddonCheck,
  AddonReview,
  AddonStatus,
  InstalledAddon,
  Proposal,
  Source,
  SourceLink,
} from '../api'
import { plural } from './text'

export const proposalKey = (p: { source: Source; projectId: string }) =>
  `${p.source}:${p.projectId}`

export const sure = (p: Proposal | undefined) =>
  p !== undefined && (p.confidence === 'high' || p.confidence === 'certain')

/** The project an addon is known as: its confirmed one, or a sure preselected match. */
export function matchedProject(r: AddonReview | undefined): Proposal | undefined {
  if (!r) return undefined
  if (r.confirmed) {
    const c = r.confirmed
    return r.proposals.find((p) => p.source === c.source && p.projectId === c.projectId)
  }
  const best = r.proposals.find((p) => p.source === r.preselected)
  return sure(best) ? best : undefined
}

/** Not confirmed yet, and sure enough for "Confirm all" (mirrors `AddonReview::confirmable_in_bulk`). */
export const bulkReady = (r: AddonReview) =>
  r.confirmed === null &&
  r.contested.length === 0 &&
  sure(r.proposals.find((p) => p.source === r.preselected))

/** Not confirmed, not sure enough for "Confirm all", but found where the user could get it. */
export const toLookAt = (r: AddonReview) =>
  r.confirmed === null && !bulkReady(r) && r.proposals.some((p) => !p.withheld)

export function outcome(result: AddonCheck): string {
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
export function rowStatus(a: InstalledAddon, r: AddonReview | undefined): AddonStatus {
  // A pinned addon shows no update: it stays at its installed version.
  const update = a.ignored || a.pinned ? undefined : r?.update?.status
  if (update === 'updateAvailable') return 'updateAvailable'
  // An out-of-date interface still matters when the latest release is installed.
  if (update === 'upToDate' && a.status !== 'outOfDate') return 'upToDate'
  return a.status
}

/** Modified locally, so the installed release is unknown: offered as a replacement (#234). */
export const replaceable = (r: AddonReview | undefined) =>
  r?.local.kind === 'modifiedLocally' && r.update?.status === 'unknown'

/**
 * Whether Addonium can install the addon's update: confirmed, newer, and downloadable. An addon
 * whose files were changed can't be compared with any release, but can still be replaced with
 * the latest one after the user confirms (#234).
 */
export const canUpdate = (a: InstalledAddon, r: AddonReview | undefined) =>
  !a.ignored &&
  !a.pinned &&
  r?.confirmed != null &&
  (r.update?.status === 'updateAvailable' || replaceable(r)) &&
  r.update?.latest != null &&
  !r.update.latest.withheld

/** Sources ordered above the preselected one that can't be used now. */
export function offAbove(r: AddonReview): Source[] {
  const at = r.proposals.findIndex((p) => p.source === r.preselected)
  const above = at < 0 ? [] : r.proposals.slice(0, at)
  return [...new Set(above.filter((p) => !p.sourceUsable).map((p) => p.source))]
}

/** Whether other managers' records are what disagree about the contested projects. */
export const fromManagers = (r: AddonReview) =>
  r.proposals.filter((p) => r.contested.includes(p.source)).every((p) => p.matchedBy === 'imported')

/** Pages on source sites: the TOC's links, plus project pages a check found. */
export function pageLinks(a: InstalledAddon, r: AddonReview | undefined): SourceLink[] {
  const links = [...a.links]
  for (const p of r?.proposals ?? []) {
    if (p.url && !links.some((l) => l.source === p.source)) {
      links.push({ source: p.source, url: p.url })
    }
  }
  return links
}
