// App-wide toasts: short messages after an action ("Key verified…", "Addonium is up to date").
// Errors the user has to fix in place stay next to the control they concern; a toast is for
// outcomes, good or bad, that need no further action there.

export type ToastKind = 'success' | 'error'

export interface Toast {
  id: number
  text: string
  kind: ToastKind
}

/** How long a toast stays, in milliseconds. */
const DURATION = 4000

let nextId = 1

export const toasts = $state<Toast[]>([])

export function dismissToast(id: number) {
  const index = toasts.findIndex((t) => t.id === id)
  if (index >= 0) toasts.splice(index, 1)
}

/** Shows a message for a few seconds. */
export function toast(text: string, kind: ToastKind = 'success') {
  const id = nextId++
  toasts.push({ id, text, kind })
  setTimeout(() => {
    dismissToast(id)
  }, DURATION)
}
