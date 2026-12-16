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

/**
 * Shows a message for a few seconds, or until dismissed when `persistent` (for things the user
 * shouldn't miss, such as a source that was turned off).
 */
export function toast(
  text: string,
  kind: ToastKind = 'success',
  { persistent = false }: { persistent?: boolean } = {},
) {
  const id = nextId++
  toasts.push({ id, text, kind })
  if (!persistent) {
    setTimeout(() => {
      dismissToast(id)
    }, DURATION)
  }
}
