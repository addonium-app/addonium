// The app's own update state, shared by the status bar and Settings so they always agree.
// Checking happens because the user clicked, or because they switched automatic checks on
// (hard rule 8, spec §9). Installing never starts by itself.

import { checkForUpdate, installUpdate, lastUpdateCheck, preferences, type UpdateInfo } from './api'
import { toast } from './toast.svelte'

export type UpdateState =
  | { kind: 'unknown' }
  | { kind: 'checking' }
  | { kind: 'current' }
  | { kind: 'available'; update: UpdateInfo }
  | { kind: 'installing'; update: UpdateInfo; percent: number | null }
  | { kind: 'error'; message: string }

/** At most one automatic check a day (spec §9). */
const DAY_MS = 24 * 60 * 60 * 1000
/** How often an open app re-evaluates whether a day has passed. */
const RECHECK_MS = 60 * 60 * 1000

export const updates = $state<{ state: UpdateState; lastChecked: number | null; now: number }>({
  state: { kind: 'unknown' },
  lastChecked: null,
  // Ticks every minute so "5 minutes ago" stays true while the app is open.
  now: Date.now(),
})

const dateTime = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' })

/** Whether a check or an install is running. */
export function updateBusy(): boolean {
  return updates.state.kind === 'checking' || updates.state.kind === 'installing'
}

/** "just now", "5 minutes ago", "3 hours ago", or a date and time. */
export function describeLastChecked(ms: number | null, now: number = updates.now): string {
  if (ms === null) return 'never'
  const minutes = Math.floor((now - ms) / 60000)
  if (minutes < 1) return 'just now'
  if (minutes < 60) return `${String(minutes)} minute${minutes === 1 ? '' : 's'} ago`
  const hours = Math.floor(minutes / 60)
  if (hours < 24) return `${String(hours)} hour${hours === 1 ? '' : 's'} ago`
  return dateTime.format(ms)
}

const timeOnly = new Intl.DateTimeFormat(undefined, { timeStyle: 'short' })
const dateOnly = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium' })
const DAY = 24 * 60 * 60 * 1000

/** "today at 14:05", "yesterday at 09:12", or "on 14 Dec 2026 at 10:05". */
export function describeCheckedOn(ms: number, now: number = updates.now): string {
  // Compare calendar dates as the user's locale and time zone show them.
  const day = dateOnly.format(ms)
  const time = timeOnly.format(ms)
  if (day === dateOnly.format(now)) return `today at ${time}`
  if (day === dateOnly.format(now - DAY)) return `yesterday at ${time}`
  return `on ${day} at ${time}`
}

/**
 * Asks addonium.app for a newer version. `quiet` (automatic checks) only speaks up when an
 * update is found; a check the user asked for always reports its outcome as a toast.
 */
export async function checkForUpdates({ quiet = false }: { quiet?: boolean } = {}) {
  if (updateBusy()) return
  updates.state = { kind: 'checking' }
  try {
    const update = await checkForUpdate()
    updates.lastChecked = Date.now()
    updates.now = updates.lastChecked
    if (update) {
      updates.state = { kind: 'available', update }
      toast(`Addonium ${update.version} is available.`)
    } else {
      updates.state = { kind: 'current' }
      if (!quiet) toast('Addonium is up to date.')
    }
  } catch {
    const message = 'Couldn’t reach addonium.app. Check your connection and try again.'
    updates.state = { kind: 'error', message }
    if (!quiet) toast(message, 'error')
  }
}

/** Downloads and installs the available update, showing progress; restarts when done. */
export async function installAvailableUpdate() {
  const current = updates.state
  if (current.kind !== 'available') return
  const update = current.update
  updates.state = { kind: 'installing', update, percent: null }
  try {
    await installUpdate((percent) => {
      if (updates.state.kind === 'installing') updates.state = { ...updates.state, percent }
    })
    // On success the app restarts and this line isn't reached.
  } catch {
    updates.state = { kind: 'available', update }
    toast('The update couldn’t be installed. Try again later.', 'error')
  }
}

/** Checks quietly if the user switched automatic checks on and a day has passed. */
async function maybeCheckAutomatically() {
  try {
    if (!(await preferences()).checkAppUpdates) return
    const last = updates.lastChecked
    if (last === null || Date.now() - last >= DAY_MS) await checkForUpdates({ quiet: true })
  } catch {
    // Preferences unreadable: don't check.
  }
}

let started = false

/**
 * Loads when the last check happened and, only if the user opted in, checks once a day: at
 * launch when due, then whenever a day has passed while the app is open. Call once, after setup.
 */
export async function startUpdateChecks() {
  if (started) return
  started = true
  try {
    updates.lastChecked = await lastUpdateCheck()
  } catch {
    updates.lastChecked = null
  }
  setInterval(() => {
    updates.now = Date.now()
  }, 60_000)
  await maybeCheckAutomatically()
  setInterval(() => void maybeCheckAutomatically(), RECHECK_MS)
}
