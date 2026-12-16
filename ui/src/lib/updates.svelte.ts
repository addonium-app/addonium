// The app's own update state, shared by the status bar and Settings so they always agree.
// Checking and installing only happen because the user clicked, or (with #46) because they
// switched automatic checks on (hard rule 8). Installing never starts by itself (spec §9).

import { checkForUpdate, installUpdate, type UpdateInfo } from './api'
import { toast } from './toast.svelte'

export type UpdateState =
  | { kind: 'idle' }
  | { kind: 'checking' }
  | { kind: 'current' }
  | { kind: 'available'; update: UpdateInfo }
  | { kind: 'installing'; update: UpdateInfo; percent: number | null }
  | { kind: 'error'; message: string }

export const updates = $state<{ state: UpdateState }>({ state: { kind: 'idle' } })

/** Whether a check or an install is running. */
export function updateBusy(): boolean {
  return updates.state.kind === 'checking' || updates.state.kind === 'installing'
}

/** Asks addonium.app for a newer version; the outcome is shown as a toast. */
export async function checkForUpdates() {
  if (updateBusy()) return
  updates.state = { kind: 'checking' }
  try {
    const update = await checkForUpdate()
    if (update) {
      updates.state = { kind: 'available', update }
      toast(`Addonium ${update.version} is available.`)
    } else {
      updates.state = { kind: 'current' }
      toast('Addonium is up to date.')
    }
  } catch {
    const message = 'Couldn’t reach addonium.app. Check your connection and try again.'
    updates.state = { kind: 'error', message }
    toast(message, 'error')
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
