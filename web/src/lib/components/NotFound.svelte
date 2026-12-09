<script lang="ts">
  // The page of a location that no route accepts.
  import {getAppStore} from '../../context.js';
  import {mobxObservable} from '../../util/mobxObservable.svelte.js';

  const app = getAppStore();
  const url = mobxObservable(() => app.notFoundRoute.url);
</script>

<h1>Not found</h1>
<p>This page does not exist.</p>
<p>
  <code class="url">{url()}</code>
</p>
