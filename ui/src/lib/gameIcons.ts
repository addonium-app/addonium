// Caches game icons per folder for the session: each is read from the game's app bundle once.
import { gameIcon } from './api'

const cache = new Map<string, Promise<string | null>>()

export function iconFor(folder: string): Promise<string | null> {
  let icon = cache.get(folder)
  if (!icon) {
    icon = gameIcon(folder).catch(() => null)
    cache.set(folder, icon)
  }
  return icon
}
