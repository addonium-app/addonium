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
