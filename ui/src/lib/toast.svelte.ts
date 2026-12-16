// App-wide toasts: short messages after an action ("Key verified…", "Addonium is up to date").
// Errors the user has to fix in place stay next to the control they concern; a toast is for
// outcomes, good or bad, that need no further action there.

export type ToastKind = 'success' | 'error'

export interface Toast {
  id: number
  text: string
  kind: ToastKind
  /** A phrase of `text` shown as a link; clicking it runs `run` and closes the toast. */
  link?: ToastLink
}

export interface ToastLink {
  /** Must appear in the toast's text, for example "Settings → Sources". */
  phrase: string
  run: () => void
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
  { persistent = false, link }: { persistent?: boolean; link?: ToastLink } = {},
) {
  const id = nextId++
  toasts.push({ id, text, kind, ...(link && text.includes(link.phrase) ? { link } : {}) })
  if (!persistent) {
    setTimeout(() => {
      dismissToast(id)
    }, DURATION)
  }
}
