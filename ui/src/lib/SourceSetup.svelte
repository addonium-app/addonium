<script lang="ts">
  import { onMount } from 'svelte'
  import ChevronDown from '@lucide/svelte/icons/chevron-down'
  import ChevronUp from '@lucide/svelte/icons/chevron-up'
  import ExternalLink from '@lucide/svelte/icons/external-link'
  import {
    openHelp,
    removeSourceKey,
    saveSourceKey,
    setSourceEnabled,
    setSourceOrder,
    sourceSetup,
    type HelpTopic,
    type Source,
    type SourceState,
  } from './api'

  interface Props {
    /** Called whenever the sources change (for example, to enable Continue). */
    onchange?: (states: SourceState[]) => void
  }

  let { onchange }: Props = $props()

  interface SourceInfo {
    name: string
    intro: string
    steps: string[]
    help?: { topic: HelpTopic; label: string }
  }

  const info: Record<Source, SourceInfo> = {
    curseforge: {
      name: 'CurseForge',
      intro: 'CurseForge gives every account its own API key, free of charge.',
      steps: [
        'Sign in to the CurseForge for Studios console.',
        'Open API keys and copy your key.',
        'Paste it below and choose Verify.',
      ],
      help: { topic: 'curseforge-keys', label: 'Open the CurseForge console' },
    },
    wago: {
      name: 'Wago Addons',
      intro: 'Wago Addons gives API keys to its Patreon supporters.',
      steps: [
        'Sign in to addons.wago.io.',
        'Open your account’s API keys and create a key.',
        'Paste it below and choose Verify.',
      ],
      help: { topic: 'wago-keys', label: 'Open Wago API keys' },
    },
    wowinterface: {
      name: 'WoWInterface',
      intro: 'WoWInterface doesn’t need a key. Turn it on to use addons published there.',
      steps: [],
    },
    github: {
      name: 'GitHub',
      intro: 'Addons published as GitHub releases. Coming in a later version.',
      steps: [],
    },
  }

  let states = $state<SourceState[]>([])
  let selected = $state<Source>('curseforge')
  let keyInput = $state('')
  let replacing = $state(false)
  let busy = $state(false)
  let message = $state<{ kind: 'ok' | 'error'; text: string } | null>(null)

  const current = $derived(states.find((s) => s.source === selected))

  function update(next: SourceState[]) {
    states = next
    onchange?.(next)
  }

  function statusText(s: SourceState): string {
    if (!s.available) return 'Coming soon'
    if (s.enabled) return 'On'
    if (s.key === 'required' && !s.hasKey) return 'Needs a key'
    return 'Off'
  }

  function select(source: Source) {
    selected = source
    keyInput = ''
    replacing = false
    message = null
  }

  onMount(async () => {
    try {
      update(await sourceSetup())
      const first = states.find((s) => s.available)
      if (first) selected = first.source
    } catch {
      message = { kind: 'error', text: 'Couldn’t read your sources.' }
    }
  })

  async function run(action: () => Promise<SourceState[]>, ok?: string) {
    busy = true
    message = null
    try {
      update(await action())
      if (ok) message = { kind: 'ok', text: ok }
      return true
    } catch (e) {
      message = { kind: 'error', text: typeof e === 'string' ? e : 'Something went wrong.' }
      return false
    } finally {
      busy = false
    }
  }

  async function verify(event: SubmitEvent) {
    event.preventDefault()
    const source = selected
    const name = info[source].name
    const saved = await run(
      () => saveSourceKey(source, keyInput),
      `Key verified and saved in your Keychain. ${name} is on.`,
    )
    if (saved) {
      keyInput = ''
      replacing = false
    }
  }

  function move(index: number, by: -1 | 1) {
    const target = index + by
    const moved = states[index]
    const other = states[target]
    if (!moved || !other) return
    const order = states.map((s) => s.source)
    order[index] = other.source
    order[target] = moved.source
    void run(() => setSourceOrder(order))
  }
</script>

<div class="setup">
  <ol class="list" aria-label="Sources, in order of preference">
    {#each states as s, i (s.source)}
      <li class:selected={s.source === selected}>
        <button
          class="pick"
          aria-current={s.source === selected ? 'true' : undefined}
          onclick={() => {
            select(s.source)
          }}
        >
          <span class="name">{info[s.source].name}</span>
          <span class="status" class:on={s.enabled}>{statusText(s)}</span>
        </button>
        <span class="order">
          <button
            onclick={() => {
              move(i, -1)
            }}
            disabled={i === 0 || busy}
            aria-label="Prefer {info[s.source].name} more"
            title="Move up"
          >
            <ChevronUp size={14} />
          </button>
          <button
            onclick={() => {
              move(i, 1)
            }}
            disabled={i === states.length - 1 || busy}
            aria-label="Prefer {info[s.source].name} less"
            title="Move down"
          >
            <ChevronDown size={14} />
          </button>
        </span>
      </li>
    {/each}
  </ol>

  <section class="detail" aria-live="polite">
    {#if current}
      {@const about = info[current.source]}
      <h3>{about.name}</h3>
      <p>{about.intro}</p>

      {#if about.steps.length > 0 && current.available && (!current.hasKey || replacing)}
        <ol class="steps">
          {#each about.steps as step (step)}<li>{step}</li>{/each}
        </ol>
      {/if}
      {#if about.help && current.available && (!current.hasKey || replacing)}
        {@const help = about.help}
        <button class="link" onclick={() => openHelp(help.topic)}>
          {help.label}
          <ExternalLink size={13} aria-hidden="true" />
        </button>
      {/if}

      {#if !current.available}
        <!-- Nothing to set up yet. -->
      {:else if current.key === 'none'}
        <label class="toggle">
          <input
            type="checkbox"
            checked={current.enabled}
            disabled={busy}
            onchange={(e) => {
              const on = e.currentTarget.checked
              void run(() => setSourceEnabled(current.source, on))
            }}
          />
          Use {about.name}
        </label>
      {:else if current.hasKey && !replacing}
        <p class="saved">A key is saved in your Keychain.</p>
        <label class="toggle">
          <input
            type="checkbox"
            checked={current.enabled}
            disabled={busy}
            onchange={(e) => {
              const on = e.currentTarget.checked
              void run(() => setSourceEnabled(current.source, on))
            }}
          />
          Use {about.name}
        </label>
        <div class="actions">
          <button onclick={() => (replacing = true)} disabled={busy}>Replace key</button>
          <button
            onclick={() =>
              run(() => removeSourceKey(current.source), 'Key removed from your Keychain.')}
            disabled={busy}
          >
            Remove key
          </button>
        </div>
      {:else}
        <form onsubmit={verify}>
          <label for="key-{current.source}">{about.name} API key</label>
          <div class="field">
            <input
              id="key-{current.source}"
              type="password"
              autocomplete="off"
              spellcheck="false"
              bind:value={keyInput}
              disabled={busy}
            />
            <button class="primary" type="submit" disabled={busy || keyInput.trim() === ''}>
              {busy ? 'Verifying…' : 'Verify'}
            </button>
          </div>
          <p class="private">This key is tied to your account; keep it private.</p>
        </form>
        {#if replacing}
          <button class="link" onclick={() => (replacing = false)}>Keep the saved key</button>
        {/if}
      {/if}

      {#if message}
        <p class={message.kind} role={message.kind === 'error' ? 'alert' : 'status'}>
          {message.text}
        </p>
      {/if}
    {/if}
  </section>
</div>

<style>
  .setup {
    display: grid;
    grid-template-columns: 230px 1fr;
    gap: 20px;
    align-items: start;
  }

  .list {
    list-style: none;
    margin: 0;
    padding: 4px;
    border-radius: 10px;
    background: var(--surface);
    border: 1px solid var(--border);
  }

  .list li {
    display: flex;
    align-items: center;
    gap: 4px;
    border-radius: 7px;
  }

  .list li.selected {
    background: color-mix(in srgb, var(--accent) 14%, transparent);
  }

  .pick {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 1px;
    padding: 7px 10px;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
    border-radius: 7px;
  }

  .name {
    font-weight: 600;
  }

  .status {
    font-size: 12px;
    color: var(--muted);
  }

  .status.on {
    color: var(--accent);
    font-weight: 600;
  }

  .order {
    display: flex;
    flex-direction: column;
    padding-right: 4px;
  }

  .order button {
    display: grid;
    place-items: center;
    width: 22px;
    height: 18px;
    padding: 0;
    border: 0;
    border-radius: 4px;
    background: none;
    color: var(--muted);
    cursor: pointer;
  }

  .order button:disabled {
    opacity: 0.3;
    cursor: default;
  }

  .detail {
    padding: 16px 20px;
    border-radius: 10px;
    background: var(--surface);
    border: 1px solid var(--border);
    min-height: 220px;
  }

  h3 {
    margin: 0 0 6px;
    font-size: 16px;
  }

  p {
    margin: 0 0 10px;
  }

  .steps {
    margin: 0 0 10px;
    padding-left: 20px;
  }

  label {
    display: block;
    font-weight: 600;
    margin: 12px 0 6px;
  }

  .toggle {
    display: flex;
    align-items: center;
    gap: 8px;
    font-weight: 500;
  }

  .field {
    display: flex;
    gap: 8px;
  }

  input[type='password'] {
    flex: 1;
    font: inherit;
    padding: 6px 10px;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--fg);
  }

  button {
    font: inherit;
    padding: 6px 14px;
    border-radius: 7px;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--fg);
    cursor: pointer;
  }

  button:disabled {
    opacity: 0.6;
    cursor: default;
  }

  button.primary {
    background: var(--accent);
    border-color: var(--accent);
    color: #fff;
  }

  button.link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 0;
    border: 0;
    background: none;
    color: var(--accent);
  }

  .actions {
    display: flex;
    gap: 8px;
    margin-top: 12px;
  }

  .private,
  .saved {
    font-size: 13px;
    color: var(--muted);
    margin-top: 6px;
  }

  .ok {
    color: var(--accent);
    margin-top: 12px;
  }

  .error {
    color: #c0392b;
    margin-top: 12px;
  }
</style>
