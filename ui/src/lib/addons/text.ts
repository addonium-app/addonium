// Wording shared by the Addons pane's components.
import type { GroupReason, Proposal, ReleaseChannel, Source, UpdateProgress } from '../api'

/** Source names in the Addons pane (shorter than `sources.ts`: "Wago", not "Wago Addons"). */
export const sourceName: Record<Source, string> = {
  curseforge: 'CurseForge',
  wago: 'Wago',
  wowinterface: 'WoWInterface',
  github: 'GitHub',
  tukui: 'Tukui',
  gitlab: 'GitLab',
}

export const plural = (n: number, word: string, many = `${word}s`) =>
  `${String(n)} ${n === 1 ? word : many}`

export const listed = (names: string[]) =>
  names.length < 3
    ? names.join(' and ')
    : `${names.slice(0, -1).join(', ')} and ${names[names.length - 1] ?? ''}`

const dateFormat = new Intl.DateTimeFormat(undefined, {
  day: 'numeric',
  month: 'short',
  year: 'numeric',
})
export const date = (ms: number | null) => (ms === null ? '—' : dateFormat.format(new Date(ms)))

export const reasonText: Record<GroupReason, string> = {
  root: 'Main folder',
  hint: 'Names this addon in its TOC',
  sharedSourceId: 'Same project ID',
  siblingPrefix: 'Same name prefix as its siblings',
  prefixDependency: 'Requires the main folder',
  nameExtension: 'Named after the main folder',
  sameRelease: 'Comes in the same download',
}

export const channelName = { stable: '', beta: 'beta ', alpha: 'alpha ' } as const

export const channelText: Record<ReleaseChannel, string> = {
  stable: 'Stable releases',
  beta: 'Beta and stable',
  alpha: 'Everything, alphas included',
}

export const confidenceText: Record<Proposal['confidence'], string> = {
  certain: 'Your files are exactly a release from this project.',
  high: 'A sure match.',
  medium: 'A likely match. Check it’s the right addon before confirming.',
  low: 'A guess from its name.',
}

/** The same, once the user confirmed that proposal: no "before confirming" advice (#247). */
export const confirmedText: Record<Proposal['confidence'], string> = {
  ...confidenceText,
  medium: 'A likely match.',
}

export type RowProgress = UpdateProgress | { kind: 'queued' }

export function progressText(p: RowProgress | undefined): string {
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
