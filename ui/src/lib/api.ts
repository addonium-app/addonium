// Typed wrappers around Tauri commands. Each wrapper mirrors one #[tauri::command]
// in src-tauri; keep names and shapes in sync (typed bindings are tracked separately).
import { invoke } from '@tauri-apps/api/core'

export interface AppInfo {
  name: string
  version: string
}

export function getAppInfo(): Promise<AppInfo> {
  return invoke<AppInfo>('app_info')
}

export interface UpdateInfo {
  version: string
  notes: string | null
  date: string | null
}

/** Asks addonium.app for a newer version. Only call on a user action (hard rule 8). */
export function checkForUpdate(): Promise<UpdateInfo | null> {
  return invoke<UpdateInfo | null>('check_for_update')
}

/** Downloads, verifies and installs the update, then restarts the app. */
export function installUpdate(): Promise<void> {
  return invoke('install_update')
}
