<script lang="ts">
  // The error of a load: the code, the message and the details of the error of the API.
  // The component shows nothing when `error` is `null`.
  import type {ApiError} from '../api/nazarickApi.js';

  interface Props {
    /** The message of the error, or `null`. */
    error: string | null;
    /** The error of the API, or `null` when the error is another error. */
    apiError: ApiError | null;
  }

  let {error, apiError}: Props = $props();

  let hasDetails = $derived(apiError !== null && Object.keys(apiError.details).length > 0);
</script>

{#if error !== null}
  <div class="error-box" role="alert">
    {#if apiError !== null}
      <code class="code">{apiError.code}</code>
    {/if}
    <span class="message">{error}</span>
    {#if apiError !== null && hasDetails}
      <code class="details">{JSON.stringify(apiError.details)}</code>
    {/if}
  </div>
{/if}
