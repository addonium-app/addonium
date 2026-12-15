<script lang="ts" module>
  import type { AddonStatus } from './api'

  export const statusText: Record<AddonStatus, string> = {
    upToDate: 'Up to date',
    updateAvailable: 'Update available',
    outOfDate: 'Out of date for this game version',
    notForThisVersion: 'Not for this game version',
    notManaged: 'Not managed by Addonium yet',
  }
</script>

<script lang="ts">
  interface Props {
    status: AddonStatus
    size?: number
  }

  let { status, size = 18 }: Props = $props()
</script>

<span class="status" title={statusText[status]}>
  <svg width={size} height={size} viewBox="0 0 20 20" aria-hidden="true">
    {#if status === 'upToDate'}
      <circle cx="10" cy="10" r="9" fill="#22a55b" />
      <path
        d="M5.8 10.4l2.8 2.8 5.6-6"
        fill="none"
        stroke="#fff"
        stroke-width="2.2"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
    {:else if status === 'updateAvailable'}
      <path d="M10 1.8l8.6 15.4H1.4z" fill="#facc15" stroke="#eab308" stroke-linejoin="round" />
      <path d="M10 7v5" stroke="#ea580c" stroke-width="2.2" stroke-linecap="round" />
      <circle cx="10" cy="14.6" r="1.25" fill="#ea580c" />
    {:else if status === 'outOfDate'}
      <circle cx="10" cy="10" r="9" fill="#f97316" />
      <path d="M10 5.4v5.4" stroke="#fff" stroke-width="2.2" stroke-linecap="round" />
      <circle cx="10" cy="14" r="1.25" fill="#fff" />
    {:else if status === 'notForThisVersion'}
      <circle cx="10" cy="10" r="9" fill="#8e8e96" />
      <path d="M5.5 14.5l9-9" stroke="#fff" stroke-width="2.2" stroke-linecap="round" />
    {:else}
      <circle cx="10" cy="10" r="8" fill="none" stroke="#a1a1aa" stroke-width="2" />
      <path d="M6.5 10h7" stroke="#a1a1aa" stroke-width="2" stroke-linecap="round" />
    {/if}
  </svg>
  <span class="visually-hidden">{statusText[status]}</span>
</span>

<style>
  .status {
    position: relative;
    display: inline-flex;
  }

  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
