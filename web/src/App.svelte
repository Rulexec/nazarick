<script lang="ts">
  // The shell of the application: the root store, the navigation, the sidebar, and the page of
  // the active route. The identity of the route store tells the page.
  //
  // The five entries of the navigation are links: their `href` is the address of the page,
  // and the router changes the page on a plain click (see `Router.start`).
  import {onDestroy, onMount} from 'svelte';
  import {fetchNazarickApi} from './lib/api/nazarickApi.js';
  import {createAppStore} from './stores/AppStore.js';
  import {setAppStore} from './context.js';
  import {COMMENTS_PATH} from './stores/routes/CommentsRoute.js';
  import {GLOBAL_HISTORY_PATH} from './stores/routes/GlobalHistoryRoute.js';
  import {SEARCH_PATH} from './stores/routes/SearchRoute.js';
  import {mobxObservable} from './util/mobxObservable.svelte.js';
  import ErrorBox from './lib/components/ErrorBox.svelte';
  import CommentsPage from './lib/components/CommentsPage.svelte';
  import GlobalHistory from './lib/components/GlobalHistory.svelte';
  import ItemHistoryPage from './lib/components/ItemHistoryPage.svelte';
  import ItemList from './lib/components/ItemList.svelte';
  import ItemPage from './lib/components/ItemPage.svelte';
  import GraphPage from './lib/components/GraphPage.svelte';
  import NotFound from './lib/components/NotFound.svelte';
  import SearchPage from './lib/components/SearchPage.svelte';
  import Sidebar from './lib/components/Sidebar.svelte';
  import {GRAPH_PATH} from './stores/routes/GraphRoute.js';

  // The root store, with the API of the daemon. The children read it with `getAppStore()`.
  const app = createAppStore(fetchNazarickApi);
  setAppStore(app);

  // The bridge to MobX. `mobxObservable` must run at the top level of the component.
  const activeRoute = mobxObservable(() => app.router.activeRoute);

  /** The name of the page of the active route. */
  const page = $derived.by(() => {
    const route = activeRoute();
    if (route === null) {
      return 'none';
    }
    if (route === app.itemsRoute) return 'items';
    if (route === app.itemRoute) return 'item';
    if (route === app.historyRoute) return 'history';
    if (route === app.searchRoute) return 'search';
    if (route === app.graphRoute) return 'graph';
    if (route === app.globalHistoryRoute) return 'global-history';
    if (route === app.commentsRoute) return 'comments';
    return 'not-found';
  });

  // The description is a dependency of the forms: an error of its load shows on each page.
  const describeError = mobxObservable(() => app.describe.error);
  const describeApiError = mobxObservable(() => app.describe.apiError);
  // The sidebar is in the DOM only when the human does not hide it.
  const sidebarHidden = mobxObservable(() => app.tree.hidden);

  onMount(() => {
    app.start();
  });

  onDestroy(() => {
    app.dispose();
  });
</script>

<header>
  <h1>Nazarick</h1>
</header>

<nav>
  <a href="/" aria-current={page === 'items' ? 'page' : undefined}>Items</a>
  <span class="sep" aria-hidden="true">|</span>
  <a href={SEARCH_PATH} aria-current={page === 'search' ? 'page' : undefined}>Search</a>
  <span class="sep" aria-hidden="true">|</span>
  <a href={GRAPH_PATH} aria-current={page === 'graph' ? 'page' : undefined}>Graph</a>
  <span class="sep" aria-hidden="true">|</span>
  <a href={GLOBAL_HISTORY_PATH} aria-current={page === 'global-history' ? 'page' : undefined}>
    History
  </a>
  <span class="sep" aria-hidden="true">|</span>
  <a href={COMMENTS_PATH} aria-current={page === 'comments' ? 'page' : undefined}>Comments</a>
  <button
    type="button"
    class="sidebar-toggle"
    aria-pressed={!sidebarHidden()}
    onclick={() => app.tree.toggleHidden()}
  >
    Sidebar
  </button>
</nav>

<div class="layout" data-sidebar={sidebarHidden() ? 'hidden' : 'shown'}>
  {#if !sidebarHidden()}
    <Sidebar />
  {/if}
  <main data-page={page}>
  <ErrorBox error={describeError()} apiError={describeApiError()} />
  {#if page === 'items'}
    <ItemList />
  {:else if page === 'item'}
    <ItemPage />
  {:else if page === 'history'}
    <ItemHistoryPage />
  {:else if page === 'search'}
    <SearchPage />
  {:else if page === 'graph'}
    <GraphPage />
  {:else if page === 'global-history'}
    <GlobalHistory />
  {:else if page === 'comments'}
    <CommentsPage />
  {:else if page === 'not-found'}
    <NotFound />
  {/if}
  </main>
</div>
