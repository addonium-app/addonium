<script lang="ts">
  import CircleAlert from '@lucide/svelte/icons/circle-alert'
  import CircleCheck from '@lucide/svelte/icons/circle-check'
  import X from '@lucide/svelte/icons/x'
  import { dismissToast, toasts } from './toast.svelte'
</script>

<!-- Always present, so screen readers announce toasts as they're added. -->
<div class="toasts" role="status" aria-live="polite">
  {#each toasts as t (t.id)}
    <div class="toast" class:error={t.kind === 'error'}>
      <span class="icon" aria-hidden="true">
        {#if t.kind === 'error'}<CircleAlert size={18} />{:else}<CircleCheck size={18} />{/if}
      </span>
      {#if t.link}
        {@const link = t.link}
        {@const at = t.text.indexOf(link.phrase)}
        <span class="text">
          {t.text.slice(0, at)}<button
            class="link"
            onclick={() => {
              dismissToast(t.id)
              link.run()
            }}
          >
            {link.phrase}
          </button>{t.text.slice(at + link.phrase.length)}
        </span>
      {:else}
        <span class="text">{t.text}</span>
      {/if}
      <button
        aria-label="Dismiss"
        onclick={() => {
          dismissToast(t.id)
        }}
      >
        <X size={14} />
      </button>
    </div>
  {/each}
</div>

<style>
  .toasts {
    position: fixed;
    left: 50%;
    bottom: 24px;
    transform: translateX(-50%);
    /* A one-column grid as wide as the widest toast: stacked toasts share one width. */
    display: grid;
    gap: 8px;
    z-index: 100;
    pointer-events: none;
  }

  .toast {
    display: flex;
    align-items: center;
    gap: 10px;
    max-width: 520px;
    padding: 10px 10px 10px 14px;
    border-radius: 10px;
    background: var(--fg);
    color: var(--bg);
    box-shadow: 0 6px 24px rgb(0 0 0 / 0.18);
    pointer-events: auto;
    animation: rise 160ms ease-out;
  }

  /* Messages may have a second line ("\n"). */
  .text {
    white-space: pre-line;
  }

  /* Only the linked phrase is clickable. */
  .text button.link {
    display: inline;
    width: auto;
    height: auto;
    padding: 0;
    border-radius: 0;
    font: inherit;
    font-weight: 600;
    opacity: 1;
    color: inherit;
    text-decoration: underline;
    text-underline-offset: 3px;
    cursor: pointer;
  }

  /* Success is green, as in the addon list's up-to-date icon. */
  .icon {
    display: inline-flex;
    color: #22a55b;
  }

  .error .icon {
    color: #ff6b5e;
  }

  button {
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    padding: 0;
    border: 0;
    border-radius: 6px;
    background: none;
    color: inherit;
    opacity: 0.7;
    cursor: pointer;
  }

  button:hover {
    opacity: 1;
  }

  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(8px);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .toast {
      animation: none;
    }
  }
</style>
