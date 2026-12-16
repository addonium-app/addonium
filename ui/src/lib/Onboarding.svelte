<script lang="ts">
  import { onMount, tick } from 'svelte'
  import Check from '@lucide/svelte/icons/check'
  import SourceSetup from './SourceSetup.svelte'
  import markUrl from './brand/mark-symbol.svg'
  import {
    onboardingState,
    setOnboardingCompleted,
    setOnboardingStep,
    type SourceState,
  } from './api'

  interface Props {
    /** Called when the user finishes setup. */
    onDone: () => void
  }

  let { onDone }: Props = $props()

  // Steps from spec §5. Games, import, adoption and updates join as they're built (#93, #20, #46).
  type StepId = 'welcome' | 'sources' | 'done'
  interface Step {
    id: StepId
    title: string
    heading: string
    lead: string
  }
  const steps: Step[] = [
    {
      id: 'welcome',
      title: 'Welcome',
      heading: 'Welcome to Addonium',
      lead: 'Addonium keeps your World of Warcraft addons up to date, and starts the game for you.',
    },
    {
      id: 'sources',
      title: 'Sources',
      heading: 'Choose your sources',
      lead: 'Turn on the sites you get addons from. You need at least one. If an addon is on several, Addonium uses the one highest in your list.',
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
  }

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
    <h1 tabindex="-1" bind:this={heading}>{step.heading}</h1>
    <p class="lead">{step.lead}</p>

    <div class="body">
      {#if step.id === 'welcome'}
        <div class="welcome">
          <section>
            <h2>What it does</h2>
            <ul>
              <li>Finds your game versions and the addons you already have.</li>
              <li>Tells you when addons have updates, and installs them when you say so.</li>
              <li>Starts each game version through Battle.net.</li>
            </ul>
          </section>
          <section>
            <h2>Where addons come from</h2>
            <p>
              Addon authors publish their addons on websites. Addonium calls these
              <strong>sources</strong>: CurseForge, Wago Addons and WoWInterface (GitHub comes
              later). Addonium gets your addons straight from them.
            </p>
          </section>
          <section>
            <h2>How sources work</h2>
            <p>
              Some sources need a free <strong>key</strong> from your account there, so Addonium can ask
              on your behalf. You’ll set that up next; it takes a minute. Your keys stay on this Mac,
              in the Keychain.
            </p>
            <p>Addonium only contacts these sites when you ask it to, and sends nothing else.</p>
          </section>
        </div>
      {:else if step.id === 'sources'}
        <SourceSetup onchange={sourcesChanged} />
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
          onclick={() => go(index + 1)}
        >
          {step.id === 'welcome' ? 'Get started' : 'Continue'}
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

  .content {
    display: flex;
    flex-direction: column;
    padding: 52px 40px 24px;
    overflow: auto;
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
    margin: 0 0 20px;
    max-width: 640px;
    color: var(--muted);
  }

  .body {
    flex: 1;
  }

  .welcome {
    display: grid;
    gap: 18px;
    max-width: 640px;
  }

  .welcome h2 {
    margin: 0 0 6px;
    font-size: 15px;
  }

  .welcome p,
  .welcome ul {
    margin: 0 0 6px;
  }

  .welcome ul {
    padding-left: 20px;
  }

  .actions {
    display: flex;
    align-items: center;
    gap: 10px;
    padding-top: 20px;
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
