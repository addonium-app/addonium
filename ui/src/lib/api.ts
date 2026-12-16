// Typed wrappers around Tauri commands. Each wrapper mirrors one #[tauri::command] in
// src-tauri. The data types come from ./bindings, generated from the Rust structs by ts-rs
// (`cargo test`), so their shapes can't drift; CI fails if the bindings are stale.
import { Channel, invoke } from '@tauri-apps/api/core'
import type { AddonFolder } from './bindings/AddonFolder'
import type { AddonScan } from './bindings/AddonScan'
import type { AddonStatus } from './bindings/AddonStatus'
import type { AppInfo } from './bindings/AppInfo'
import type { GameVersion } from './bindings/GameVersion'
import type { GroupReason } from './bindings/GroupReason'
import type { InstalledAddon } from './bindings/InstalledAddon'
import type { InstallState } from './bindings/InstallState'
import type { InterfaceStatus } from './bindings/InterfaceStatus'
import type { KeyRequirement } from './bindings/KeyRequirement'
import type { OnboardingState } from './bindings/OnboardingState'
import type { Preferences } from './bindings/Preferences'
import type { Source } from './bindings/Source'
import type { SourceLink } from './bindings/SourceLink'
import type { SourceState } from './bindings/SourceState'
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
  KeyRequirement,
  OnboardingState,
  Preferences,
  Source,
  SourceLink,
  SourceState,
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

/** When the last successful app update check happened (ms since the epoch), or null. */
export function lastUpdateCheck(): Promise<number | null> {
  return invoke<number | null>('last_update_check')
}

/**
 * Asks addonium.app for a newer version. Only call on a user action, or when the user switched
 * automatic checks on (hard rule 8).
 */
export function checkForUpdate(): Promise<UpdateInfo | null> {
  return invoke<UpdateInfo | null>('check_for_update')
}

/**
 * Downloads, verifies and installs the update, then restarts the app. `onProgress` receives the
 * download percentage as it goes.
 */
export function installUpdate(onProgress: (percent: number) => void): Promise<void> {
  const progress = new Channel<number>()
  progress.onmessage = onProgress
  return invoke('install_update', { progress })
}

/** Every source in the user's order and its state. Keys never come back from the backend. */
export function sourceSetup(): Promise<SourceState[]> {
  return invoke<SourceState[]>('source_setup')
}

/**
 * Verifies a pasted key with its source (one request, because the user clicked Verify), then
 * stores it in the Keychain and turns the source on. Rejects with a message to show the user.
 */
export function saveSourceKey(source: Source, key: string): Promise<SourceState[]> {
  return invoke<SourceState[]>('save_source_key', { source, key })
}

/** Removes a source's key from the Keychain; a source that needs one is turned off. */
export function removeSourceKey(source: Source): Promise<SourceState[]> {
  return invoke<SourceState[]>('remove_source_key', { source })
}

/** Turns a source on or off. No network call. */
export function setSourceEnabled(source: Source, enabled: boolean): Promise<SourceState[]> {
  return invoke<SourceState[]>('set_source_enabled', { source, enabled })
}

/** Saves the source order, preferred first. */
export function setSourceOrder(order: Source[]): Promise<SourceState[]> {
  return invoke<SourceState[]>('set_source_order', { order })
}

/** Whether onboarding is finished, and the step to resume at. */
export function onboardingState(): Promise<OnboardingState> {
  return invoke<OnboardingState>('onboarding_state')
}

/** Remembers the onboarding step to resume at. */
export function setOnboardingStep(step: string): Promise<void> {
  return invoke('set_onboarding_step', { step })
}

/** Marks onboarding finished, or not (to run it again). */
export function setOnboardingCompleted(completed: boolean): Promise<void> {
  return invoke('set_onboarding_completed', { completed })
}

/** The user's preferences (the defaults setup proposes until saved). */
export function preferences(): Promise<Preferences> {
  return invoke<Preferences>('preferences')
}

/** Saves the preferences. Rejects with a message to show the user. */
export function setPreferences(preferences: Preferences): Promise<void> {
  return invoke('set_preferences', { preferences })
}

/** Opens the system's folder picker; resolves to the chosen folder, or null if cancelled. */
export function chooseSyncFolder(): Promise<string | null> {
  return invoke<string | null>('choose_sync_folder')
}

/** Help pages the app may open (the backend only accepts these). */
export type HelpTopic = 'curseforge-console' | 'curseforge-api-keys' | 'wago-patreon'

/** Opens a help page in the browser. */
export function openHelp(topic: HelpTopic): Promise<void> {
  return invoke('open_help', { topic })
}

/** Every source in the user's order and its state. Keys never come back from the backend. */
export function sourceSetup(): Promise<SourceState[]> {
  return invoke<SourceState[]>('source_setup')
}

/**
 * Verifies a pasted key with its source (one request, because the user clicked Verify), then
 * stores it in the Keychain and turns the source on. Rejects with a message to show the user.
 */
export function saveSourceKey(source: Source, key: string): Promise<SourceState[]> {
  return invoke<SourceState[]>('save_source_key', { source, key })
}

/** Removes a source's key from the Keychain; a source that needs one is turned off. */
export function removeSourceKey(source: Source): Promise<SourceState[]> {
  return invoke<SourceState[]>('remove_source_key', { source })
}

/** Turns a source on or off. No network call. */
export function setSourceEnabled(source: Source, enabled: boolean): Promise<SourceState[]> {
  return invoke<SourceState[]>('set_source_enabled', { source, enabled })
}

/** Saves the source order, preferred first. */
export function setSourceOrder(order: Source[]): Promise<SourceState[]> {
  return invoke<SourceState[]>('set_source_order', { order })
}

/** Whether onboarding is finished, and the step to resume at. */
export function onboardingState(): Promise<OnboardingState> {
  return invoke<OnboardingState>('onboarding_state')
}

/** Remembers the onboarding step to resume at. */
export function setOnboardingStep(step: string): Promise<void> {
  return invoke('set_onboarding_step', { step })
}

/** Marks onboarding finished, or not (to run it again). */
export function setOnboardingCompleted(completed: boolean): Promise<void> {
  return invoke('set_onboarding_completed', { completed })
}

/** The user's preferences (the defaults setup proposes until saved). */
export function preferences(): Promise<Preferences> {
  return invoke<Preferences>('preferences')
}

/** Saves the preferences. Rejects with a message to show the user. */
export function setPreferences(preferences: Preferences): Promise<void> {
  return invoke('set_preferences', { preferences })
}

/** Opens the system's folder picker; resolves to the chosen folder, or null if cancelled. */
export function chooseSyncFolder(): Promise<string | null> {
  return invoke<string | null>('choose_sync_folder')
}

/** Help pages the app may open (the backend only accepts these). */
export type HelpTopic = 'curseforge-console' | 'curseforge-api-keys' | 'wago-patreon'

/** Opens a help page in the browser. */
export function openHelp(topic: HelpTopic): Promise<void> {
  return invoke('open_help', { topic })
}
