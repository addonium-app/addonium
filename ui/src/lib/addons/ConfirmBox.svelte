<script lang="ts">
  // A question in an addon's details before an action that changes files: what will happen,
  // then the action and Cancel. Styled by the pane's stylesheet.
  import type { Snippet } from 'svelte'

  interface Props {
    /** The question, for assistive technology. */
    label: string
    /** The action's button text. */
    action: string
    onConfirm: () => void
    onCancel: () => void
    /** Disables the action while something else runs. */
    busy?: boolean
    /** Disables Cancel too (while the action itself runs). */
    cancelBusy?: boolean
    /** A destructive action, in red; otherwise the primary colour. */
    danger?: boolean
    /** The text is a warning. */
    warn?: boolean
    /** A class on the box, for its placement. */
    class?: string
    children: Snippet
  }

  let {
    label,
    action,
    onConfirm,
    onCancel,
    busy = false,
    cancelBusy = false,
    danger = false,
    warn = false,
    class: className,
    children,
  }: Props = $props()
</script>

<div class={className} role="alertdialog" aria-label={label}>
  <p class="hint" class:warn>{@render children()}</p>
  <div class="actions">
    <button class={danger ? 'danger' : 'primary'} disabled={busy} onclick={onConfirm}>
      {action}
    </button>
    <button disabled={cancelBusy} onclick={onCancel}>Cancel</button>
  </div>
</div>
