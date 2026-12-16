// App-wide toasts: short confirmations after an action ("Key verified…"). Errors the user has to
// act on stay next to the control they concern; toasts are for things that went right.

export interface Toast {
  id: number
  text: string
}

/** How long a toast stays, in milliseconds. */
const DURATION = 4000

let nextId = 1

export const toasts = $state<Toast[]>([])

export function dismissToast(id: number) {
  const index = toasts.findIndex((t) => t.id === id)
  if (index >= 0) toasts.splice(index, 1)
}

/** Shows a confirmation for a few seconds. */
export function toast(text: string) {
  const id = nextId++
  toasts.push({ id, text })
  setTimeout(() => {
    dismissToast(id)
  }, DURATION)
}
