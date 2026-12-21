// Typed wrappers around Tauri commands. Each wrapper mirrors one #[tauri::command] in
// src-tauri. The data types come from ./bindings, generated from the Rust structs by ts-rs
// (`cargo test`), so their shapes can't drift; CI fails if the bindings are stale.
import { Channel, invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import type { AddonCheck } from './bindings/AddonCheck'
import type { AddonFolder } from './bindings/AddonFolder'
import type { AddonReview } from './bindings/AddonReview'
import type { AddonScan } from './bindings/AddonScan'
import type { AddonStatus } from './bindings/AddonStatus'
import type { AllVersionsProgress } from './bindings/AllVersionsProgress'
import type { AppInfo } from './bindings/AppInfo'
import type { CheckProgress } from './bindings/CheckProgress'
import type { GameBackups } from './bindings/GameBackups'
import type { Channel as ReleaseChannel } from './bindings/Channel'
import type { GameVersion } from './bindings/GameVersion'
import type { GameVersionUpdates } from './bindings/GameVersionUpdates'
import type { GroupReason } from './bindings/GroupReason'
import type { InstalledAddon } from './bindings/InstalledAddon'
import type { InstalledRelease } from './bindings/InstalledRelease'
import type { InstallState } from './bindings/InstallState'
import type { InterfaceStatus } from './bindings/InterfaceStatus'
import type { LocalStatus } from './bindings/LocalStatus'
import type { KeyRequirement } from './bindings/KeyRequirement'
import type { KeyImport } from './bindings/KeyImport'
import type { KeyImportReport } from './bindings/KeyImportReport'
import type { ImportFailure } from './bindings/ImportFailure'
import type { ImportSummary } from './bindings/ImportSummary'
import type { KnownManager } from './bindings/KnownManager'
import type { ManagerSummary } from './bindings/ManagerSummary'
import type { OnboardingState } from './bindings/OnboardingState'
import type { Preferences } from './bindings/Preferences'
import type { Proposal } from './bindings/Proposal'
import type { Source } from './bindings/Source'
import type { SourceLink } from './bindings/SourceLink'
import type { SourceState } from './bindings/SourceState'
import type { UpdateBatch } from './bindings/UpdateBatch'
import type { UpdateInfo } from './bindings/UpdateInfo'
import type { UpdateProgress } from './bindings/UpdateProgress'
import type { FoundAddon } from './bindings/FoundAddon'
import type { FoundOffer } from './bindings/FoundOffer'
import type { InstalledNew } from './bindings/InstalledNew'
import type { SearchFailure } from './bindings/SearchFailure'
import type { SearchResults } from './bindings/SearchResults'
import type { WowInstall } from './bindings/WowInstall'
import type { WtfBackup } from './bindings/WtfBackup'

export type {
  FoundAddon,
  FoundOffer,
  InstalledNew,
  SearchFailure,
  SearchResults,
  AddonCheck,
  AddonFolder,
  AddonReview,
  CheckProgress,
  AddonScan,
  AddonStatus,
  AllVersionsProgress,
  AppInfo,
  GameBackups,
  GameVersion,
  GameVersionUpdates,
  GroupReason,
  ImportFailure,
  ImportSummary,
  InstalledAddon,
  InstalledRelease,
  InstallState,
  InterfaceStatus,
  KeyImport,
  KeyImportReport,
  KeyRequirement,
  KnownManager,
  LocalStatus,
  ManagerSummary,
  OnboardingState,
  Preferences,
  Proposal,
  ReleaseChannel,
  Source,
  SourceLink,
  SourceState,
  UpdateBatch,
  UpdateInfo,
  UpdateProgress,
  WowInstall,
  WtfBackup,
}

/**
 * Runs `handler` when the user chooses Addonium → Settings… (⌘,) in the native menu bar. The
 * event name mirrors `menu::OPEN_SETTINGS_EVENT` in src-tauri. Resolves to a function that stops
 * listening.
 */
export function onMenuSettings(handler: () => void): Promise<UnlistenFn> {
  return listen('open-settings', handler)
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

/** Records whether Addonium should leave an addon alone in this game version. */
export function setAddonIgnored(folder: string, addon: string, ignored: boolean): Promise<void> {
  return invoke('set_addon_ignored', { folder, addon, ignored })
}

/** Pins an addon at its installed version (no updates, Update all included), or unpins it. */
export function setAddonPinned(folder: string, addon: string, pinned: boolean): Promise<void> {
  return invoke('set_addon_pinned', { folder, addon, pinned })
}

/**
 * Sets the release channel a confirmed addon follows. Returns the game version's reviews, which
 * show the new channel's latest release when this session checked it.
 */
export function setAddonChannel(
  folder: string,
  addon: string,
  channel: ReleaseChannel,
): Promise<AddonReview[]> {
  return invoke<AddonReview[]>('set_addon_channel', { folder, addon, channel })
}

/**
 * Matches the game version's addons (ignored ones skipped) to source projects, asking each
 * enabled source directly. Only call it because the user asked (hard rule 8).
 */
export function checkAddons(
  folder: string,
  onProgress: (progress: CheckProgress) => void = () => {},
): Promise<AddonCheck> {
  // Each addon's review as soon as it's known, so the list fills in row by row.
  const channel = new Channel<CheckProgress>()
  channel.onmessage = onProgress
  return invoke<AddonCheck>('check_addons', { folder, onProgress: channel })
}

/**
 * Updates addons (by main folder) to the newest release on their channel, from their confirmed
 * source. `overwriteModified` lists addons whose local changes the user agreed to replace;
 * `removeDropped`, addons whose folders the new release no longer has may go to the Trash.
 * Backs up `WTF` first when backups are on. Only call it because the user asked (hard rule 8).
 */
export function updateAddons(
  folder: string,
  addons: string[],
  overwriteModified: string[],
  removeDropped: string[],
  onProgress: (progress: UpdateProgress) => void = () => {},
): Promise<UpdateBatch> {
  const channel = new Channel<UpdateProgress>()
  channel.onmessage = onProgress
  return invoke<UpdateBatch>('update_addons', {
    folder,
    addons,
    overwriteModified,
    removeDropped,
    onProgress: channel,
  })
}

/**
 * Searches the enabled sources for addons to install in a game version (#253). Results naming
 * the same addon are merged; ones already installed say which addon they are.
 */
export function searchAddons(folder: string, text: string): Promise<SearchResults> {
  return invoke<SearchResults>('search_addons', { folder, text })
}

/**
 * The addon a pasted project page link names (#208), as a search result Install accepts. Only
 * https links to CurseForge, Wago, WoWInterface, GitHub and Tukui are read; anything else is
 * refused with an explanation, and nothing is fetched.
 */
export function findLink(folder: string, link: string): Promise<SearchResults> {
  return invoke<SearchResults>('find_link', { folder, link })
}

/** A found project's logo as a `data:` URL, or null when its source has none to show. */
export function addonLogo(
  folder: string,
  source: Source,
  projectId: string,
): Promise<string | null> {
  return invoke<string | null>('addon_logo', { folder, source, projectId })
}

/** Installs a project a search found: its newest stable release, with its source confirmed. */
export function installAddon(
  folder: string,
  source: Source,
  projectId: string,
  onProgress: (progress: UpdateProgress) => void = () => {},
): Promise<InstalledNew> {
  const channel = new Channel<UpdateProgress>()
  channel.onmessage = onProgress
  return invoke<InstalledNew>('install_addon', { folder, source, projectId, onProgress: channel })
}

/**
 * What Addonium installed for the game version's addons that can be rolled back: each record
 * has a previous release from the source the addon is still confirmed at. Asks no source.
 */
export function rollbackTargets(folder: string): Promise<InstalledRelease[]> {
  return invoke<InstalledRelease[]>('rollback_targets', { folder })
}

/**
 * Rolls one addon (by main folder) back to the release Addonium installed before, downloading
 * it again from its confirmed source. `overwriteModified`: the user agreed to replace local
 * changes; `removeDropped`: folders the release doesn't have may go to the Trash. Backs up `WTF`
 * first when backups are on. Only call it after the user confirmed (hard rule 8).
 */
export function rollBackAddon(
  folder: string,
  addon: string,
  overwriteModified: boolean,
  removeDropped: boolean,
  onProgress: (progress: UpdateProgress) => void = () => {},
): Promise<UpdateBatch> {
  const channel = new Channel<UpdateProgress>()
  channel.onmessage = onProgress
  return invoke<UpdateBatch>('roll_back_addon', {
    folder,
    addon,
    overwriteModified,
    removeDropped,
    onProgress: channel,
  })
}

/**
 * Moves an addon's folders (by main folder) to the Trash, after backing up `WTF` when backups
 * are on, and forgets what Addonium stored about it. Returns where the backup went. Only call it
 * after the user confirmed.
 */
export function removeAddon(folder: string, addon: string): Promise<string | null> {
  return invoke<string | null>('remove_addon', { folder, addon })
}

/** This session's last check for the game version plus every confirmed mapping. No network. */
export function addonReviews(folder: string): Promise<AddonReview[]> {
  return invoke<AddonReview[]>('addon_reviews', { folder })
}

/** Confirms one of the proposals from this session's check; returns the updated reviews. */
export function confirmAddonSource(
  folder: string,
  addon: string,
  source: Source,
  projectId: string,
): Promise<AddonReview[]> {
  return invoke<AddonReview[]>('confirm_addon_source', { folder, addon, source, projectId })
}

/** Confirms every sure (High or Certain) preselected match not yet confirmed. */
export function confirmAllAddonSources(folder: string): Promise<AddonReview[]> {
  return invoke<AddonReview[]>('confirm_all_addon_sources', { folder })
}

/** Forgets where an addon comes from. */
export function forgetAddonSource(folder: string, addon: string): Promise<AddonReview[]> {
  return invoke<AddonReview[]>('forget_addon_source', { folder, addon })
}

/** Opens a source page in the browser (only links the scan or a check produced are accepted). */
export function openSourceLink(url: string): Promise<void> {
  return invoke('open_source_link', { url })
}

/** The game's own app icon as a data: URL, or null. */
export function gameIcon(folder: string): Promise<string | null> {
  return invoke<string | null>('game_icon', { folder })
}

/** When a game version's addons were last checked for updates (ms since the epoch), or null. */
/**
 * Checks and updates every game version with confirmed addons, one after another, each with its
 * own WTF backup. Leaves out ignored, pinned and locally modified addons. Only call it because the
 * user asked (hard rule 8).
 */
export function updateAllGameVersions(
  onProgress: (progress: AllVersionsProgress) => void = () => {},
): Promise<GameVersionUpdates[]> {
  const channel = new Channel<AllVersionsProgress>()
  channel.onmessage = onProgress
  return invoke<GameVersionUpdates[]>('update_all_game_versions', { onProgress: channel })
}

export function addonsLastChecked(folder: string): Promise<number | null> {
  return invoke<number | null>('addons_last_checked', { folder })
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

/** Turns off sources whose needed key is missing; returns them. Run at launch. */
export function reconcileSources(): Promise<Source[]> {
  return invoke<Source[]>('reconcile_sources')
}

/**
 * Verifies a pasted key with its source (one request, because the user clicked Verify), then
 * stores it in the Keychain and turns the source on. Rejects with a message to show the user.
 */
export function saveSourceKey(source: Source, key: string): Promise<SourceState[]> {
  return invoke<SourceState[]>('save_source_key', { source, key })
}

/**
 * Imports the CurseForge, Wago and GitHub keys instawow keeps: reads its settings file once,
 * verifies each key with its source and stores the ones that work. Sources that already have a
 * key keep it. Only results come back, never keys. Rejects with a message to show the user.
 */
export function importInstawowKeys(): Promise<KeyImportReport> {
  return invoke<KeyImportReport>('import_instawow_keys')
}

/** Removes a source's key from the Keychain; a source that needs one is turned off. */
export function removeSourceKey(source: Source): Promise<SourceState[]> {
  return invoke<SourceState[]>('remove_source_key', { source })
}

/** Turns a source on or off. No network call. */
export function setSourceEnabled(source: Source, enabled: boolean): Promise<SourceState[]> {
  return invoke<SourceState[]>('set_source_enabled', { source, enabled })
}

/**
 * Turns keeping each addon's previous version, for rolling back, on or off for a source that
 * only lists its newest release. Turning it off deletes that source's kept copies.
 */
export function setSourceKeepPrevious(source: Source, keep: boolean): Promise<SourceState[]> {
  return invoke<SourceState[]>('set_source_keep_previous', { source, keep })
}

/** Bytes the kept previous versions of a source's addons use, over every game version. */
export function keptPreviousBytes(source: Source): Promise<number> {
  return invoke<number>('kept_previous_bytes', { source })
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

/** Opens the system's folder picker for the backup folder; null if cancelled. */
export function chooseBackupFolder(): Promise<string | null> {
  return invoke<string | null>('choose_backup_folder')
}

/** Where backups go: the chosen folder, or the default in the app's data folder. */
export function backupLocation(): Promise<string> {
  return invoke<string>('backup_location')
}

/** Opens the backup folder in Finder (creating the default one if needed). */
export function revealBackupFolder(): Promise<void> {
  return invoke('reveal_backup_folder')
}

/** Each game version's `WTF` backups, newest first (game versions without any are left out). */
export function wtfBackups(): Promise<GameBackups[]> {
  return invoke<GameBackups[]>('wtf_backups')
}

/**
 * Replaces a game version's `WTF` with one of its backups (by file name, as `wtfBackups` lists
 * it), after backing up the current one. Resolves to where that backup went. Only call it after
 * the user confirmed and was asked to quit the game. Rejects with a message to show; the current
 * settings are then unchanged.
 */
export function restoreWtfBackup(folder: string, file: string): Promise<string | null> {
  return invoke<string | null>('restore_wtf_backup', { folder, file })
}

/** Whether this Mac's file exists in the sync folder (false when none is chosen). */
export function syncFileExists(): Promise<boolean> {
  return invoke<boolean>('sync_file_exists')
}

/**
 * Removes this Mac's file from the sync folder after a native confirmation. Resolves to
 * 'removed', 'cancelled', or 'none' when there was no file.
 */
export function removeSyncFile(): Promise<'removed' | 'cancelled' | 'none'> {
  return invoke<'removed' | 'cancelled' | 'none'>('remove_sync_file')
}

/** Opens the system's folder picker for a World of Warcraft folder; null if cancelled. */
export function chooseInstallFolder(): Promise<string | null> {
  return invoke<string | null>('choose_install_folder')
}

/** Install folders the user added (the default location isn't listed). */
export function extraInstalls(): Promise<string[]> {
  return invoke<string[]>('extra_installs')
}

/** Adds an install from a picked folder; resolves to all installs. Rejects with a message. */
export function addInstall(path: string): Promise<WowInstall[]> {
  return invoke<WowInstall[]>('add_install', { path })
}

/** Forgets an added install (nothing on disk changes); resolves to all installs. */
export function removeInstall(root: string): Promise<WowInstall[]> {
  return invoke<WowInstall[]>('remove_install', { root })
}

/** The managers Addonium can import from and where it would look. Reads nothing from disk. */
export function knownManagers(): Promise<KnownManager[]> {
  return invoke<KnownManager[]>('known_managers')
}

/**
 * What other addon managers on this Mac know (empty if none is found), and the ones found whose
 * data couldn't be read. Looks in their data folders: only call it after the user allowed it.
 */
export function importSummary(): Promise<ImportSummary> {
  return invoke<ImportSummary>('import_summary')
}

/** Whether matching may use other managers' records (null until chosen). */
export function useImports(): Promise<boolean | null> {
  return invoke<boolean | null>('use_imports')
}

/** Records whether matching may use other managers' records. */
export function setUseImports(on: boolean): Promise<void> {
  return invoke('set_use_imports', { on })
}

/** Help pages the app may open (the backend only accepts these). */
export type HelpTopic =
  'curseforge-console' | 'curseforge-api-keys' | 'wago-patreon' | 'github-token'

/** Opens a help page in the browser. */
export function openHelp(topic: HelpTopic): Promise<void> {
  return invoke('open_help', { topic })
}
