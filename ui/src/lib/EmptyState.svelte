<script lang="ts">
  import type { Component, Snippet } from 'svelte'

  interface Props {
    /** Lucide icon component shown in the illustration. */
    icon: Component<{ size?: number; strokeWidth?: number }>
    title: string
    text: string
    children?: Snippet
  }

  let { icon: Icon, title, text, children }: Props = $props()
</script>

<section class="empty">
  <div class="art" aria-hidden="true">
    <span class="halo"></span>
    <span class="block block-a"></span>
    <span class="block block-b"></span>
    <span class="spark"></span>
    <span class="tile"><Icon size={36} strokeWidth={1.75} /></span>
  </div>
  <h2>{title}</h2>
  <p>{text}</p>
  {@render children?.()}
</section>

<style>
  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    max-width: 420px;
    margin: 0 auto;
  }

  .art {
    position: relative;
    width: 160px;
    height: 140px;
    margin-bottom: 20px;
  }

  .halo {
    position: absolute;
    inset: 4px 14px;
    border-radius: 50%;
    background: color-mix(in srgb, var(--accent) 10%, transparent);
  }

  .tile {
    position: absolute;
    left: 50%;
    top: 50%;
    width: 76px;
    height: 76px;
    transform: translate(-50%, -50%);
    display: grid;
    place-items: center;
    border-radius: 20px;
    color: var(--accent);
    background: var(--surface);
    border: 1px solid color-mix(in srgb, var(--accent) 28%, transparent);
    box-shadow: 0 10px 24px color-mix(in srgb, var(--accent) 18%, transparent);
  }

  /* Small "add-on" blocks floating around the tile. */
  .block {
    position: absolute;
    border-radius: 6px;
    background: color-mix(in srgb, var(--accent) 22%, transparent);
  }

  .block-a {
    width: 18px;
    height: 18px;
    left: 18px;
    top: 26px;
    transform: rotate(-12deg);
  }

  .block-b {
    width: 12px;
    height: 12px;
    right: 22px;
    bottom: 22px;
    transform: rotate(18deg);
  }

  .spark {
    position: absolute;
    width: 10px;
    height: 10px;
    right: 30px;
    top: 22px;
    border-radius: 50%;
    background: var(--accent-2);
  }

  h2 {
    margin: 0 0 6px;
    font-size: 17px;
  }

  p {
    margin: 0;
    color: var(--muted);
  }
</style>
