<script lang="ts">
  // The banner of a page at an old version: the version, its time, a note, and the links
  // for the version before and the version after. The links for an old version replace the
  // entry in the history of the browser (`data-router="replace"`); the link for the current
  // version adds an entry. The component shows nothing when the page shows the current
  // version, or when the old state is not loaded.
  import {getAppStore} from '../../context.js';
  import {formatTime} from '../format.js';
  import {serializeLocation} from '../../lib/router/location.js';
  import {mobxObservable} from '../../util/mobxObservable.svelte.js';

  const app = getAppStore();

  const isOldVersion = mobxObservable(() => app.item.isOldVersion);
  const version = mobxObservable(() => app.item.version);
  const latestVersion = mobxObservable(() => app.item.latestVersion);
  const updatedAt = mobxObservable(() => app.item.item?.updated_at ?? null);
  const loading = mobxObservable(() => app.item.loading);

  /** `true` when the banner shows. */
  let visible = $derived(isOldVersion() && !loading() && version() !== null);
  /** The number of the version that the page shows (0 is never a version). */
  let current = $derived(version() ?? 0);
  /** The number of the current version of the item, or `null` when the store does not know it. */
  let latest = $derived(latestVersion());
  /** The text of the version, for example `Version 2 of 5`. */
  let label = $derived(latest === null ? `Version ${current}` : `Version ${current} of ${latest}`);
  /**
   * `true` when the version after is the current version: the page is at the latest
   * version, or the store does not know the latest version (the human opened the URL of an
   * old version directly).
   */
  let afterIsCurrent = $derived(latest === null || current === latest);

  /**
   * The address of the page of the item at a version. The two toggles stay, and the hash
   * goes. `undefined` gives the current version.
   *
   * @param version - The version to show, or `undefined` for the current version.
   */
  function hrefOfVersion(version: number | undefined): string {
    const data = app.itemRoute.data;
    if (data === null) {
      return '';
    }
    return serializeLocation(app.itemRoute.toUrl({ ...data, version, hash: undefined, replaceCounter: undefined }));
  }
</script>

{#if visible}
  <div class="version-banner" role="status">
    <span class="version">{label}</span>
    {#if updatedAt() !== null}
      <span class="at"><time datetime={updatedAt()!}>{formatTime(updatedAt()!)}</time></span>
    {/if}
    <span class="note">
      The relations and the flags of the gates are not shown for an old version.
    </span>
    <span class="actions">
      {#if current <= 1}
        <span class="disabled" aria-disabled="true">Previous version</span>
      {:else}
        <a data-router="replace" href={hrefOfVersion(current - 1)}>Previous version</a>
      {/if}
      <a
        href={hrefOfVersion(afterIsCurrent ? undefined : current + 1)}
        data-router={afterIsCurrent ? undefined : 'replace'}
      >
        {afterIsCurrent ? 'Current version' : 'Next version'}
      </a>
    </span>
  </div>
{/if}
