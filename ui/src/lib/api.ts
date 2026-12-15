// Typed wrappers around Tauri commands. Each wrapper mirrors one #[tauri::command] in
// src-tauri. The data types come from ./bindings, generated from the Rust structs by ts-rs
// (`cargo test`), so their shapes can't drift; CI fails if the bindings are stale.
import { invoke } from '@tauri-apps/api/core'
import type { AppInfo } from './bindings/AppInfo'
import type { UpdateInfo } from './bindings/UpdateInfo'

export type { AppInfo, UpdateInfo }

export function getAppInfo(): Promise<AppInfo> {
  return invoke<AppInfo>('app_info')
}

/** Asks addonium.app for a newer version. Only call on a user action (hard rule 8). */
export function checkForUpdate(): Promise<UpdateInfo | null> {
  return invoke<UpdateInfo | null>('check_for_update')
}

/** Downloads, verifies and installs the update, then restarts the app. */
export function installUpdate(): Promise<void> {
  return invoke('install_update')
}
