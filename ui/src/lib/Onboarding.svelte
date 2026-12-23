<script lang="ts">
  import { onMount, tick } from 'svelte'
  import Check from '@lucide/svelte/icons/check'
  import Globe from '@lucide/svelte/icons/globe'
  import KeyRound from '@lucide/svelte/icons/key-round'
  import PackageCheck from '@lucide/svelte/icons/package-check'
  import ShieldCheck from '@lucide/svelte/icons/shield-check'
  import lockupDark from './brand/lockup-dark.svg'
  import lockupLight from './brand/lockup-light.svg'
  import GamesStep from './GamesStep.svelte'
  import ImportStep from './ImportStep.svelte'
  import PreferenceSettings from './PreferenceSettings.svelte'
  import SourceSetup from './SourceSetup.svelte'
  import markUrl from './brand/mark-symbol.svg'
  import {
    onboardingState,
    setOnboardingCompleted,
    setOnboardingStep,
    setUseImports,
    type SourceState,
  } from './api'

  interface Props {
    /** Called when the user finishes setup. */
    onDone: () => void
  }

  let { onDone }: Props = $props()

  // Steps from spec §5. Games, import, adoption and updates join as they're built (#93, #20, #46).
  type StepId = 'welcome' | 'sources' | 'games' | 'import' | 'preferences' | 'done'
  interface Step {
    id: StepId
    title: string
    heading: string
    lead: string
  }
  const allSteps: Step[] = [
    {
      id: 'welcome',
      title: 'Welcome',
      heading: 'Welcome to Addonium',
      lead: 'Your World of Warcraft addons, kept up to date. Here’s how it works.',
    },
    {
      id: 'sources',
      title: 'Sources',
      heading: 'Choose your sources',
      lead: 'Turn on the sites you get addons from. You need at least one. If an addon is on several, Addonium uses the one highest in your list.',
    },
    {
      id: 'games',
      title: 'Games',
      heading: 'Your games',
      lead: 'These are the World of Warcraft installs and game versions Addonium found. Each game version has its own addons.',
    },
    {
      id: 'import',
      title: 'Import',
      heading: 'Coming from another app?',
      lead: 'Another addon manager may already know where your addons came from. Addonium can use that, if you let it look.',
    },
    {
      id: 'preferences',
      title: 'Preferences',
      heading: 'A few choices',
      lead: 'How much Addonium does on its own. You can change all of this later in Settings.',
    },
    {
      id: 'done',
      title: 'Finish',
      heading: 'You’re all set',
      lead: 'You can change your sources at any time in Settings.',
    },
  ]

  const names: Record<string, string> = {
    curseforge: 'CurseForge',
    wago: 'Wago Addons',
    wowinterface: 'WoWInterface',
    github: 'GitHub',
    tukui: 'Tukui',
    gitlab: 'GitLab',
  }

  const steps = allSteps
  /** Whether the import step looked for other managers; until then its button reads "Skip". */
  let importLooked = $state(false)

  let index = $state(0)
  let sources = $state<SourceState[]>([])
  let heading = $state<HTMLHeadingElement | null>(null)
  let error = $state<string | null>(null)

  function stepAt(i: number): Step {
    const found = steps[i] ?? steps[0]
    if (!found) throw new Error('setup has no steps')
    return found
  }
  const step = $derived(stepAt(index))
  const enabledNames = $derived(
    sources.filter((s) => s.enabled).map((s) => names[s.source] ?? s.source),
  )
  const canContinue = $derived(step.id !== 'sources' || enabledNames.length > 0)

  onMount(async () => {
    try {
      const saved = await onboardingState()
      const resume = steps.findIndex((s) => s.id === saved.step)
      if (resume >= 0) index = resume
    } catch {
      // Start at the beginning.
    }
  })

  function sourcesChanged(next: SourceState[]) {
    sources = next
  }

  async function go(to: number) {
    index = to
    const id = steps[to]?.id
    if (id) setOnboardingStep(id).catch(() => {})
    // Move focus to the new step's heading so screen readers announce it.
    await tick()
    heading?.focus()
  }

  function next() {
    // Skipping the import step leaves other managers' records unused (#129).
    if (step.id === 'import' && !importLooked) setUseImports(false).catch(() => {})
    void go(index + 1)
  }

  async function finish() {
    try {
      await setOnboardingCompleted(true)
      onDone()
    } catch {
      error = 'Couldn’t save your setup. Try again.'
    }
  }
</script>

<div class="titlebar" data-tauri-drag-region></div>

<div class="wizard">
  <nav class="rail" aria-label="Setup steps">
    <div class="brand">
      <img src={markUrl} alt="" width="24" height="24" />
      Addonium setup
    </div>
    <ol>
      {#each steps as s, i (s.id)}
        <li
          class:current={i === index}
          class:done={i < index}
          aria-current={i === index ? 'step' : undefined}
        >
          <span class="dot" aria-hidden="true">
            {#if i < index}<Check size={12} strokeWidth={3} />{:else}{i + 1}{/if}
          </span>
          {s.title}
          {#if i < index}<span class="sr-only">(done)</span>{/if}
        </li>
      {/each}
    </ol>
  </nav>

  <main class="content">
    <p class="progress">Step {index + 1} of {steps.length}</p>
    <h1 tabindex="-1" bind:this={heading} class:logo={step.id === 'welcome'}>
      {#if step.id === 'welcome'}
        <span class="sr-only">Welcome to</span>
        <img class="lockup light" src={lockupLight} alt="Addonium" />
        <img class="lockup dark" src={lockupDark} alt="Addonium" />
      {:else}
        {step.heading}
      {/if}
    </h1>
    <p class="lead">{step.lead}</p>

    <div class="body">
      {#if step.id === 'welcome'}
        <div class="welcome">
          <section class="feature">
            <span class="art violet" aria-hidden="true">
              <PackageCheck size={36} strokeWidth={1.6} />
            </span>
            <div>
              <h2>Your addons, always up to date</h2>
              <p>
                Addonium finds your game versions and the addons you already have. It tells you when
                there are updates and installs them when you say so. It also starts each game
                version for you.
              </p>
            </div>
          </section>
          <section class="feature flip">
            <span class="art amber" aria-hidden="true"><Globe size={36} strokeWidth={1.6} /></span>
            <div>
              <h2>Where addons come from</h2>
              <p>
                Addon authors publish their addons on websites. Addonium calls these
                <strong>sources</strong>: CurseForge, Wago Addons, WoWInterface, GitHub, GitLab and
                Tukui. Addonium gets your addons straight from them.
              </p>
              <p>
                You put your sources in order. If an addon is on more than one, Addonium uses the
                one highest in your list.
              </p>
            </div>
          </section>
          <section class="feature">
            <span class="art violet" aria-hidden="true">
              <KeyRound size={36} strokeWidth={1.6} />
            </span>
            <div>
              <h2>Keys, kept private</h2>
              <p>
                Some sources need a free <strong>key</strong> from your account there, so Addonium can
                ask on your behalf. You’ll set that up next; it takes a minute.
              </p>
              <p>Your keys are stored securely on this computer, in your system’s keychain.</p>
            </div>
          </section>
          <section class="feature flip">
            <span class="art amber" aria-hidden="true">
              <ShieldCheck size={36} strokeWidth={1.6} />
            </span>
            <div>
              <h2>Nothing sent behind your back</h2>
              <p>
                Addonium makes no unnecessary network calls. It only goes online when you ask it to,
                or for something you’ve switched on yourself in Settings, like checking for Addonium
                updates automatically.
              </p>
              <p>No tracking, no analytics, nothing sent anywhere else.</p>
            </div>
          </section>
        </div>
      {:else if step.id === 'sources'}
        <SourceSetup onchange={sourcesChanged} />
      {:else if step.id === 'games'}
        <GamesStep />
      {:else if step.id === 'import'}
        <ImportStep bind:looked={importLooked} />
      {:else if step.id === 'preferences'}
        <PreferenceSettings />
      {:else}
        <p>
          {#if enabledNames.length > 0}
            Addonium will use {enabledNames.join(', ')}.
          {/if}
          Your installed addons will be matched to these sources.
        </p>
      {/if}
    </div>

    {#if error}<p class="error" role="alert">{error}</p>{/if}

    <footer class="actions">
      {#if index > 0}
        <button onclick={() => go(index - 1)}>Back</button>
      {/if}
      <span class="spacer"></span>
      {#if step.id === 'sources' && !canContinue}
        <span class="hint" id="continue-hint">Turn on at least one source to continue.</span>
      {/if}
      {#if index < steps.length - 1}
        <button
          class="primary"
          disabled={!canContinue}
          aria-describedby={!canContinue ? 'continue-hint' : undefined}
          onclick={next}
        >
          {step.id === 'welcome'
            ? 'Get started'
            : step.id === 'import' && !importLooked
              ? 'Skip'
              : 'Continue'}
        </button>
      {:else}
        <button class="primary" onclick={finish}>Start using Addonium</button>
      {/if}
    </footer>
  </main>
</div>

<style>
  .wizard {
    display: grid;
    grid-template-columns: 220px 1fr;
    height: 100vh;
  }

  .rail {
    padding: 52px 16px 16px;
    background: var(--sidebar);
    border-right: 1px solid var(--border);
  }

  .brand {
    display: flex;
    align-items: center;
    gap: 10px;
    font-weight: 700;
    padding: 4px 4px 18px;
  }

  .rail ol {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .rail li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 4px;
    color: var(--muted);
  }

  .rail li.current {
    color: var(--fg);
    font-weight: 600;
  }

  .dot {
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    border: 1px solid var(--border);
    font-size: 12px;
  }

  .current .dot {
    border-color: var(--accent);
    color: var(--accent);
  }

  .done .dot {
    background: var(--accent);
    border-color: var(--accent);
    color: #fff;
  }

  /* The step's content scrolls; the progress line, heading and actions stay put. */
  .content {
    display: flex;
    flex-direction: column;
    min-height: 0;
    padding: 44px 40px 20px;
  }

  .progress {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  h1 {
    margin: 4px 0 6px;
    font-size: 24px;
    outline: none;
  }

  .lead {
    margin: 0 0 16px;
    max-width: 640px;
    color: var(--muted);
  }

  .body {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }

  .welcome {
    display: grid;
    gap: 24px;
    max-width: 780px;
  }

  .feature {
    display: grid;
    grid-template-columns: 72px 1fr;
    align-items: center;
    gap: 20px;
  }

  .feature.flip {
    grid-template-columns: 1fr 72px;
  }

  .feature.flip .art {
    order: 2;
  }

  .art {
    display: grid;
    place-items: center;
    width: 72px;
    height: 72px;
    border-radius: 18px;
  }

  .art.violet {
    background: color-mix(in srgb, var(--accent) 16%, transparent);
    color: var(--accent);
  }

  .art.amber {
    background: color-mix(in srgb, var(--accent-2) 20%, transparent);
    color: color-mix(in srgb, var(--accent-2) 75%, var(--fg));
  }

  .feature h2 {
    margin: 0 0 4px;
    font-size: 16px;
  }

  .feature p {
    margin: 0 0 10px;
  }

  .feature p:last-child {
    margin-bottom: 0;
  }

  .feature h2 + p {
    margin-top: 2px;
  }

  h1.logo {
    margin: 6px 0 6px;
  }

  .lockup {
    height: 48px;
    width: auto;
    display: block;
  }

  .lockup.dark {
    display: none;
  }

  @media (prefers-color-scheme: dark) {
    .lockup.light {
      display: none;
    }

    .lockup.dark {
      display: block;
    }
  }

  .actions {
    display: flex;
    align-items: center;
    gap: 10px;
    padding-top: 16px;
    border-top: 1px solid var(--border);
    margin-top: 12px;
  }

  .spacer {
    flex: 1;
  }

  .hint {
    font-size: 13px;
    color: var(--muted);
  }

  button {
    font: inherit;
    padding: 7px 16px;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--fg);
    cursor: pointer;
  }

  button:disabled {
    opacity: 0.5;
    cursor: default;
  }

  button.primary {
    background: var(--accent);
    border-color: var(--accent);
    color: #fff;
  }

  .error {
    color: #c0392b;
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
    white-space: nowrap;
  }
</style>
