<script lang="ts">
  // The badge of a status: an icon and a colour by group of the status, and the name of the
  // status. The group comes from the answer of `describe`. The icon has no name for a screen
  // reader: the text of the badge is the name of the status.
  import {getAppStore} from '../../context.js';
  import type {Kind} from '../api/schemas.js';
  import {mobxObservable} from '../../util/mobxObservable.svelte.js';
  import {statusGroupOf} from '../status/statusGroup.js';

  const app = getAppStore();

  let {status, kind}: {status: string; kind: Kind} = $props();

  const describe = mobxObservable(() => app.describe.output);
  const group = $derived(statusGroupOf(status, kind, describe()));
</script>

<span class="badge status-badge" data-group={group}>
  {#if group === 'todo'}
    <svg class="icon" viewBox="0 0 12 12" width="12" height="12" aria-hidden="true" focusable="false">
      <circle cx="6" cy="6" r="4.5" fill="none" stroke="currentColor" stroke-width="1.5" />
    </svg>
  {:else if group === 'doing'}
    <svg class="icon" viewBox="0 0 12 12" width="12" height="12" aria-hidden="true" focusable="false">
      <circle cx="6" cy="6" r="4.5" fill="none" stroke="currentColor" stroke-width="1.5" />
      <path d="M6 1.5 A4.5 4.5 0 0 1 6 10.5 Z" fill="currentColor" />
    </svg>
  {:else if group === 'done'}
    <svg class="icon" viewBox="0 0 12 12" width="12" height="12" aria-hidden="true" focusable="false">
      <path
        d="M2 6.5 L5 9.5 L10 3"
        fill="none"
        stroke="currentColor"
        stroke-width="1.8"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
    </svg>
  {:else if group === 'stopped'}
    <svg class="icon" viewBox="0 0 12 12" width="12" height="12" aria-hidden="true" focusable="false">
      <path
        d="M3 3 L9 9 M9 3 L3 9"
        fill="none"
        stroke="currentColor"
        stroke-width="1.8"
        stroke-linecap="round"
      />
    </svg>
  {:else}
    <svg class="icon" viewBox="0 0 12 12" width="12" height="12" aria-hidden="true" focusable="false">
      <circle cx="6" cy="6" r="2.5" fill="none" stroke="currentColor" stroke-width="1.5" />
    </svg>
  {/if}
  <span class="name">{status}</span>
</span>
