// Which Settings tab is shown. Shared, so other parts of the app (a toast, the status bar) can
// open Settings on the right tab; Settings reopens on the last tab used in the session.

export type SettingsTab = 'general' | 'sources' | 'launcher' | 'backups'

export const settingsNav = $state<{ tab: SettingsTab }>({ tab: 'general' })
