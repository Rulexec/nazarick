<script lang="ts">
  // The sidebar: the three actions on the root of the tree, the error of the root, and the
  // tree. The logic is in `TreeStore`: the component shows the state and sends the actions
  // of the human.
  import {getAppStore} from '../../context.js';
  import {mobxObservable} from '../../util/mobxObservable.svelte.js';
  import ErrorBox from './ErrorBox.svelte';
  import Tree from './Tree.svelte';

  const app = getAppStore();

  const loading = mobxObservable(() => app.tree.rootLoading);
  const error = mobxObservable(() => app.tree.rootError);
  const apiError = mobxObservable(() => app.tree.rootApiError);
  // The tree is there when the roots are read, even when the config has no root: the tree
  // says then that the key of the config gives the roots.
  const hasTree = mobxObservable(() => !app.tree.rootLoading && app.tree.rootError === null);
  const isDefaultRoot = mobxObservable(() => app.tree.isDefaultRoot);
  const hasParent = mobxObservable(() => app.tree.hasParent);
  const canUseCurrent = mobxObservable(() => app.tree.canUseCurrent);
</script>

<aside class="sidebar" aria-label="Tree of the entries">
  <div class="tree-actions" role="group" aria-label="Root of the tree">
    <button
      type="button"
      title="The roots of the config: the key 'root_items' of each project."
      disabled={isDefaultRoot()}
      onclick={() => app.tree.useDefaultRoot()}
    >
      Root
    </button>
    <button
      type="button"
      title="The parent of the node that became the root."
      disabled={!hasParent()}
      onclick={() => app.tree.useParent()}
    >
      Parent
    </button>
    <button
      type="button"
      title="The item that is open in the page becomes the root."
      disabled={!canUseCurrent()}
      onclick={() => app.tree.useCurrentAsRoot()}
    >
      Use as root
    </button>
  </div>

  <ErrorBox error={error()} apiError={apiError()} />

  {#if loading()}
    <p class="loading">Loading the tree...</p>
  {/if}

  {#if hasTree()}
    <Tree />
  {/if}
</aside>
