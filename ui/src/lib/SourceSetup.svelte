<script lang="ts">
  import { onMount } from 'svelte'
  import ChevronDown from '@lucide/svelte/icons/chevron-down'
  import ChevronUp from '@lucide/svelte/icons/chevron-up'
  import Copy from '@lucide/svelte/icons/copy'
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
  import { toast } from './toast.svelte'

  interface Props {
    /** Called whenever the sources change (for example, to enable Continue). */
    onchange?: (states: SourceState[]) => void
  }

  let { onchange }: Props = $props()

  /** One piece of an instruction: text, bold text, a help link, or the copy icon. */
  type Part = string | { strong: string } | { link: HelpTopic; text: string } | { icon: 'copy' }

  interface SourceInfo {
    name: string
    intro: string
    steps: Part[][]
    /** What the key is called in its field's label. */
    keyName?: string
  }

  const pasteAndVerify: Part[] = ['Paste it below and choose ', { strong: 'Verify' }, '.']

  const info: Record<Source, SourceInfo> = {
    curseforge: {
      name: 'CurseForge',
      intro: 'CurseForge gives you a free personal key. Here’s how to get it:',
      steps: [
        [
          'Log in or sign up to the ',
          { link: 'curseforge-console', text: 'CurseForge for Studios console' },
          '.',
        ],
        [
          'Click ',
          { strong: 'API keys' },
          ' in the sidebar, or ',
          { link: 'curseforge-api-keys', text: 'open API keys directly' },
          '.',
        ],
        ['Click the copy icon ', { icon: 'copy' }, ' next to your key.'],
        pasteAndVerify,
      ],
    },
    wago: {
      name: 'Wago Addons',
      intro:
        'Wago Addons gives keys to people who support it on Patreon, at the Addon Supporter tier or higher. The cheaper Supporter tier doesn’t include a key. Here’s how to get yours:',
      steps: [
        ['Open the ', { link: 'wago-patreon', text: 'Wago Patreon page' }, '.'],
        [
          'Sign in with your ',
          { strong: 'Patreon' },
          ' account. If Wago asks you to create a Wago account first, do that, then open the page again.',
        ],
        ['Copy the API key shown on the page.'],
        pasteAndVerify,
      ],
    },
    wowinterface: {
      name: 'WoWInterface',
      intro: 'WoWInterface doesn’t need a key. Turn it on to use addons published there.',
      steps: [],
    },
    github: {
      name: 'GitHub',
      intro:
        'GitHub doesn’t need a key. Turn it on to use addons published as GitHub releases. A free token is optional: it lets Addonium check more often (5,000 times an hour instead of 60).',
      keyName: 'GitHub token',
      steps: [
        [
          'Open ',
          { link: 'github-token', text: 'new fine-grained token' },
          ' on GitHub and sign in.',
        ],
        [
          'Give it a name, and under ',
          { strong: 'Repository access' },
          ' leave ',
          { strong: 'Public repositories' },
          '. It needs no permissions.',
        ],
        ['Choose ', { strong: 'Generate token' }, ' and copy it.'],
        pasteAndVerify,
      ],
    },
  }

  let states = $state<SourceState[]>([])
  let selected = $state<Source>('curseforge')
  let keyInput = $state('')
  let replacing = $state(false)
  /** Whether the optional key's form is open. */
  let addingKey = $state(false)
  let busy = $state(false)
  /** An error to show next to the controls; confirmations are toasts. */
  let error = $state<string | null>(null)

  const current = $derived(states.find((s) => s.source === selected))
  /** Whether the key field is shown (its errors appear right above it). */
  const showingForm = $derived(
    current !== undefined &&
      current.available &&
      current.key !== 'none' &&
      (replacing || (!current.hasKey && (current.key === 'required' || addingKey))),
  )
  /** Whether the on/off switch is shown: always, unless a required key is still missing. */
  const showingToggle = $derived(
    current !== undefined &&
      current.available &&
      !(current.key === 'required' && (!current.hasKey || replacing)),
  )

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
    addingKey = false
    error = null
  }

  onMount(async () => {
    try {
      update(await sourceSetup())
      const first = states.find((s) => s.available)
      if (first) selected = first.source
    } catch {
      error = 'Couldn’t read your sources.'
    }
  })

  async function run(action: () => Promise<SourceState[]>, ok?: string) {
    busy = true
    error = null
    try {
      update(await action())
      if (ok) toast(ok)
      return true
    } catch (e) {
      error = typeof e === 'string' ? e : 'Something went wrong.'
      return false
    } finally {
      busy = false
    }
  }

  async function verify(event: SubmitEvent) {
    event.preventDefault()
    const source = selected
    const saved = await run(
      () => saveSourceKey(source, keyInput),
      'Key verified and stored securely on this computer.',
    )
    if (saved) {
      keyInput = ''
      replacing = false
      addingKey = false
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
      {#if about.steps.length === 0 || !current.hasKey || replacing}
        <p>{about.intro}</p>
      {/if}

      {#if showingToggle}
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
      {/if}

      {#if current.available && current.key === 'optional' && !current.hasKey && !addingKey}
        <button class="link" onclick={() => (addingKey = true)}>
          Add a {about.keyName ?? 'key'} (optional)
        </button>
      {/if}

      {#if about.steps.length > 0 && showingForm}
        <ol class="steps">
          {#each about.steps as step, i (i)}
            <li>
              {#each step as part, j (j)}
                {#if typeof part === 'string'}{part}{:else if 'strong' in part}<strong>
                    {part.strong}
                  </strong>{:else if 'link' in part}{@const topic = part.link}<button
                    class="link inline"
                    onclick={() => openHelp(topic)}
                  >
                    {part.text}
                  </button>{:else}<span class="icon" role="img" aria-label="copy icon">
                    <Copy size={13} aria-hidden="true" />
                  </span>{/if}
              {/each}
            </li>
          {/each}
        </ol>
      {/if}

      {#if showingForm}
        <form onsubmit={verify}>
          <label for="key-{current.source}">{about.keyName ?? `${about.name} API key`}</label>
          {#if error}
            <p class="error field-error" id="key-error-{current.source}" role="alert">{error}</p>
          {/if}
          <div class="field">
            <input
              id="key-{current.source}"
              aria-describedby={error
                ? `key-error-${current.source} key-note-${current.source}`
                : `key-note-${current.source}`}
              aria-invalid={error ? 'true' : undefined}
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
          <p class="private" id="key-note-{current.source}">
            This key is tied to your account; keep it private. It’s stored securely in your system’s
            keychain.
          </p>
        </form>
        {#if replacing}
          <button class="link" onclick={() => (replacing = false)}>Keep the saved key</button>
        {:else if addingKey}
          <button class="link" onclick={() => (addingKey = false)}>Not now</button>
        {/if}
      {/if}

      {#if error && !showingForm}
        <p class="error" role="alert">{error}</p>
      {/if}
      {#if current.hasKey && !replacing && current.key !== 'none'}
        <p class="saved">A key is stored securely on this computer.</p>
      {/if}
      {#if current.available && current.hasKey && !replacing && current.key !== 'none'}
        <div class="actions">
          <button onclick={() => (replacing = true)} disabled={busy}>Replace key</button>
          <button
            onclick={() =>
              run(() => removeSourceKey(current.source), 'Key removed from this computer.')}
            disabled={busy}
          >
            Remove key
          </button>
        </div>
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

  .steps li + li {
    margin-top: 4px;
  }

  button.inline {
    display: inline;
    text-decoration: underline;
    text-underline-offset: 2px;
  }

  .icon {
    display: inline-flex;
    vertical-align: -2px;
    padding: 1px 3px;
    border: 1px solid var(--border);
    border-radius: 4px;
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

  .private {
    font-size: 13px;
    color: var(--muted);
    margin-top: 6px;
  }

  /* The stored key's state, under the on/off switch. */
  .saved {
    color: var(--muted);
    margin-top: 12px;
  }

  .error {
    color: #c0392b;
    margin-top: 12px;
  }

  .error.field-error {
    margin: 0 0 6px;
  }

  input[aria-invalid='true'] {
    border-color: #c0392b;
  }
</style>
