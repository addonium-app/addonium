<script lang="ts">
  import Gamepad2 from '@lucide/svelte/icons/gamepad-2'
  import { iconFor } from './gameIcons'

  interface Props {
    folder: string
    size: number
  }

  let { folder, size }: Props = $props()

  let src = $state<string | null>(null)

  $effect(() => {
    let cancelled = false
    src = null
    void iconFor(folder).then((icon) => {
      if (!cancelled) src = icon
    })
    return () => {
      cancelled = true
    }
  })
</script>

{#if src}
  <img {src} alt="" width={size} height={size} />
{:else}
  <span class="fallback" style:width="{size}px" style:height="{size}px" aria-hidden="true">
    <Gamepad2 size={Math.round(size * 0.42)} strokeWidth={1.5} />
  </span>
{/if}

<style>
  img {
    display: block;
  }

  .fallback {
    display: grid;
    place-items: center;
    border-radius: 22%;
    color: var(--muted);
    background: color-mix(in srgb, var(--fg) 7%, transparent);
  }
</style>
