// Typed wrappers around Tauri commands. Each wrapper mirrors one #[tauri::command] in
// src-tauri. The data types come from ./bindings, generated from the Rust structs by ts-rs
// (`cargo test`), so their shapes can't drift; CI fails if the bindings are stale.
import { invoke } from '@tauri-apps/api/core'
import type { AddonFolder } from './bindings/AddonFolder'
import type { AddonScan } from './bindings/AddonScan'
import type { AddonStatus } from './bindings/AddonStatus'
import type { AppInfo } from './bindings/AppInfo'
import type { GameVersion } from './bindings/GameVersion'
import type { GroupReason } from './bindings/GroupReason'
import type { InstalledAddon } from './bindings/InstalledAddon'
import type { InstallState } from './bindings/InstallState'
import type { InterfaceStatus } from './bindings/InterfaceStatus'
import type { Source } from './bindings/Source'
import type { SourceLink } from './bindings/SourceLink'
import type { UpdateInfo } from './bindings/UpdateInfo'
import type { WowInstall } from './bindings/WowInstall'

export type {
  AddonFolder,
  AddonScan,
  AddonStatus,
  AppInfo,
  GameVersion,
  GroupReason,
  InstalledAddon,
  InstallState,
  InterfaceStatus,
  Source,
  SourceLink,
  UpdateInfo,
  WowInstall,
}

export function getAppInfo(): Promise<AppInfo> {
  return invoke<AppInfo>('app_info')
}

/** Finds WoW installs in the default locations. Read-only; makes no network calls. */
export function discoverInstalls(): Promise<WowInstall[]> {
  return invoke<WowInstall[]>('discover_installs')
}

/** Game versions for the launcher, in the user's order; leftovers are left out. */
export function launcherGames(): Promise<GameVersion[]> {
  return invoke<GameVersion[]>('launcher_games')
}

/** Saves the launcher order (game-version folder names). */
export function setLauncherOrder(order: string[]): Promise<void> {
  return invoke('set_launcher_order', { order })
}

/** Installed addons for a game version, grouped (read-only; cached until they change). */
export function addonScan(folder: string): Promise<AddonScan> {
  return invoke<AddonScan>('addon_scan', { folder })
}

/** Opens a source page in the browser (only links the scan generated are accepted). */
export function openSourceLink(url: string): Promise<void> {
  return invoke('open_source_link', { url })
}

/** The game's own app icon as a data: URL, or null. */
export function gameIcon(folder: string): Promise<string | null> {
  return invoke<string | null>('game_icon', { folder })
}

/** Asks addonium.app for a newer version. Only call on a user action (hard rule 8). */
export function checkForUpdate(): Promise<UpdateInfo | null> {
  return invoke<UpdateInfo | null>('check_for_update')
}

/** Downloads, verifies and installs the update, then restarts the app. */
export function installUpdate(): Promise<void> {
  return invoke('install_update')
}
