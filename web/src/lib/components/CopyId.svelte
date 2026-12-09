<script lang="ts">
  // The control that copies the reference of an item (`#<id>`, for example `#24`) to the
  // clipboard. In the header of a page, the button shows the digits of the id (`showId`).
  // Beside an id, it shows an icon with no text: its name for a reader of the screen comes
  // from the attribute `title`. After a copy, the button shows `Copied` for 2000 ms.
  import {onDestroy} from 'svelte';

  let {id, showId = false}: {id: number; showId?: boolean} = $props();

  /** The id of the last copy, or `null` when the 2000 ms ended. */
  let copiedId = $state<number | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;

  /** `true` the short time after a copy. A new id ends the message `Copied`. */
  const copied = $derived(copiedId === id);

  /** The clipboard of the browser is available (`navigator.clipboard`). */
  const clipboardAvailable = typeof navigator !== 'undefined' && navigator.clipboard !== undefined;

  onDestroy(() => {
    clearTimeout(timer);
  });

  /** Copies the reference of the item to the clipboard. */
  async function copyId(): Promise<void> {
    try {
      await navigator.clipboard.writeText('#' + id);
      copiedId = id;
      clearTimeout(timer);
      timer = setTimeout(() => {
        copiedId = null;
      }, 2000);
    } catch {
      // The browser refuses the copy: the page shows nothing.
    }
  }
</script>

<button
  type="button"
  class="copy-id"
  title={'Copy #' + id}
  disabled={!clipboardAvailable}
  onclick={copyId}
>
  {#if copied}
    Copied
  {:else if showId}
    {id}
  {:else}
    <svg class="icon" viewBox="0 0 12 12" width="12" height="12" aria-hidden="true" focusable="false">
      <rect
        x="1.5"
        y="3.5"
        width="7"
        height="7"
        rx="1.5"
        fill="none"
        stroke="currentColor"
        stroke-width="1.5"
      />
      <path
        d="M4 3.5V3A1.5 1.5 0 0 1 5.5 1.5H9A1.5 1.5 0 0 1 10.5 3V6.5A1.5 1.5 0 0 1 9 8H8.5"
        fill="none"
        stroke="currentColor"
        stroke-width="1.5"
      />
    </svg>
  {/if}
</button>
