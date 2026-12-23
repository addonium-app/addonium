// Source names as players know them, shared by every view.
import type { Source } from './api'

export const sourceName: Record<Source, string> = {
  curseforge: 'CurseForge',
  wago: 'Wago Addons',
  wowinterface: 'WoWInterface',
  github: 'GitHub',
  tukui: 'Tukui',
  gitlab: 'GitLab',
}

/** Sources that publish beta and alpha releases, so an addon can follow those channels. */
export const hasChannels: Record<Source, boolean> = {
  curseforge: true,
  wago: true,
  wowinterface: false,
  github: true,
  tukui: false,
  gitlab: true,
}
