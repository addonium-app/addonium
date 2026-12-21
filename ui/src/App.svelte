<script lang="ts">
  import { onMount, type Component } from 'svelte'
  import Gamepad2 from '@lucide/svelte/icons/gamepad-2'
  import Newspaper from '@lucide/svelte/icons/newspaper'
  import Package from '@lucide/svelte/icons/package'
  import Settings from '@lucide/svelte/icons/settings'
  import AddonsPane from './lib/AddonsPane.svelte'
  import EmptyState from './lib/EmptyState.svelte'
  import LauncherPane from './lib/LauncherPane.svelte'
  import Onboarding from './lib/Onboarding.svelte'
  import SettingsPane from './lib/SettingsPane.svelte'
  import StatusBar from './lib/StatusBar.svelte'
  import Toasts from './lib/Toasts.svelte'
  import markUrl from './lib/brand/mark-symbol.svg'
  import {
    getAppInfo,
    onboardingState,
    onMenuSettings,
    reconcileSources,
    setOnboardingCompleted,
    type AppInfo,
  } from './lib/api'
  import { settingsNav } from './lib/settingsNav.svelte'
  import { sourceName } from './lib/sources'
  import { toast } from './lib/toast.svelte'
  import { startUpdateChecks } from './lib/updates.svelte'

  type Pane = 'launcher' | 'addons' | 'news' | 'settings'
  interface PaneInfo {
    id: Pane
    label: string
    blurb: string
    icon: Component<{ size?: number; strokeWidth?: number }>
    upcoming?: string[]
  }

  const mainPanes: PaneInfo[] = [
    {
      id: 'launcher',
      label: 'Launcher',
      blurb: 'Launch each game version through Battle.net.',
      icon: Gamepad2,
    },
    {
      id: 'addons',
      label: 'Addons',
      blurb: 'Your addons from every source, in one list.',
      icon: Package,
    },
    {
      id: 'news',
      label: 'News',
      blurb: 'Headlines for the game versions you play.',
      icon: Newspaper,
    },
  ]
  const settingsPane: PaneInfo = {
    id: 'settings',
    label: 'Settings',
    blurb: 'How Addonium works for you.',
    icon: Settings,
    upcoming: [],
  }
  const allPanes = [...mainPanes, settingsPane]

  let active = $state<Pane>('addons')
  /** Setup runs until the user finishes it (spec §5); it can be run again from Settings. */
  let view = $state<'loading' | 'setup' | 'app'>('loading')

  async function runSetupAgain() {
    try {
      await setOnboardingCompleted(false)
      view = 'setup'
    } catch {
      // Stay in the app; nothing changed.
    }
  }

  function openSourcesSettings() {
    settingsNav.tab = 'sources'
    active = 'settings'
  }

  function setupDone() {
    view = 'app'
    active = 'addons'
  }

  // Automatic update checks (opt-in) start once the main app is shown, never during setup.
  $effect(() => {
    if (view === 'app' && info) void startUpdateChecks()
  })
  let info = $state<AppInfo | null>(null)
  /** Game version shown in the Addons pane (folder name); the Launcher can set it. */
  let addonsGame = $state<string | null>(null)

  function showAddons(folder: string) {
    addonsGame = folder
    active = 'addons'
  }
  const current = $derived(allPanes.find((p) => p.id === active) ?? settingsPane)

  // Addonium → Settings… (⌘,) in the native menu bar opens Settings once setup is done. The
  // menu owns the shortcut, so there is no keyboard handler here.
  onMount(() => {
    const listening = onMenuSettings(() => {
      if (view === 'app') active = 'settings'
    })
    // In a plain browser (vite dev without Tauri) there is no menu to listen to.
    listening.catch(() => {})
    return () => {
      void listening
        .then((stop) => {
          stop()
        })
        .catch(() => {})
    }
  })

  onMount(async () => {
    try {
      info = await getAppInfo()
      view = (await onboardingState()).completed ? 'app' : 'setup'
      // Heal sources left on without their key, and say so (settings only; no keychain read).
      // In the main app, clicking the toast opens Settings → Sources.
      const inApp = view === 'app'
      for (const source of await reconcileSources()) {
        toast(
          `Source ${sourceName[source]} was turned off because its key is missing.\nAdd it again in Settings → Sources.`,
          'error',
          {
            persistent: true,
            ...(inApp ? { link: { phrase: 'Settings → Sources', run: openSourcesSettings } } : {}),
          },
        )
      }
    } catch {
      // Running in a plain browser (vite dev without Tauri): no backend to ask.
      info = null
      view = 'app'
    }
  })
</script>

{#if view === 'setup'}
  <Onboarding onDone={setupDone} />
{:else if view === 'app'}
  {#snippet navButton(pane: PaneInfo)}
    <button
      class:active={pane.id === active}
      aria-current={pane.id === active ? 'page' : undefined}
      onclick={() => (active = pane.id)}
    >
      <span class="nav-icon" aria-hidden="true"><pane.icon size={16} strokeWidth={2} /></span>
      {pane.label}
    </button>
  {/snippet}

  <!-- Unified title bar: the window is dragged (and zoomed on double-click) from this strip. -->
  <div class="titlebar" data-tauri-drag-region></div>

  <div class="shell">
    <nav class="sidebar" aria-label="Panes">
      <div class="brand">
        <img src={markUrl} alt="" width="24" height="24" />
        Addonium
      </div>
      {#each mainPanes as pane (pane.id)}
        {@render navButton(pane)}
      {/each}
      <div class="sidebar-bottom">
        {@render navButton(settingsPane)}
      </div>
    </nav>

    <main class="pane">
      <header class="pane-header">
        <h1>{current.label}</h1>
        <p class="muted">{current.blurb}</p>
      </header>
      {#if current.id === 'launcher'}
        <LauncherPane onShowAddons={showAddons} />
      {:else if current.id === 'addons'}
        <AddonsPane bind:selected={addonsGame} onOpenSources={openSourcesSettings} />
      {:else if current.id === 'settings'}
        <SettingsPane {info} onRunSetup={runSetupAgain} />
      {:else}
        <div class="pane-body">
          <EmptyState
            icon={current.icon}
            title="Nothing here yet"
            text="This pane arrives in a later milestone."
          />
        </div>
      {/if}
    </main>

    <StatusBar {info} />
  </div>
{/if}

<Toasts />
