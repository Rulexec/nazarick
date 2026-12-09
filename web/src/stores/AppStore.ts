import {makeAutoObservable} from 'mobx';
import {fetchNazarickApi, type NazarickApi} from '../lib/api/nazarickApi.js';
import {Router} from '../lib/router/Router.js';
import {AllCommentsStore} from './AllCommentsStore.js';
import {DescribeStore} from './DescribeStore.js';
import {GlobalHistoryStore} from './GlobalHistoryStore.js';
import {GraphStore} from './GraphStore.js';
import {ItemHistoryStore} from './ItemHistoryStore.js';
import {ItemCommentsStore} from './ItemCommentsStore.js';
import {ItemStore} from './ItemStore.js';
import {ItemsListStore} from './ItemsListStore.js';
import {SearchStore} from './SearchStore.js';
import {TreeStore} from './TreeStore.js';
import {
  CommentsRoute,
  GlobalHistoryRoute,
  GraphRoute,
  HistoryRoute,
  ItemRoute,
  ItemsRoute,
  NotFoundRoute,
  SearchRoute
} from './routes/index.js';

/**
 * The root store.
 *
 * It has the router and the eight route stores. The stores of the data are lazy: the first
 * read makes the store. A component gets the root store with `getAppStore()`, and it reads
 * the stores that its page needs. The store of the tree of the sidebar is `tree`, the store
 * of the comments of the page of an item is `itemComments`, and the store of the page of the
 * comments of all the pages is `comments`.
 */
export class AppStore {
  readonly router: Router;
  readonly itemsRoute: ItemsRoute;
  readonly itemRoute: ItemRoute;
  readonly historyRoute: HistoryRoute;
  readonly searchRoute: SearchRoute;
  readonly graphRoute: GraphRoute;
  readonly globalHistoryRoute: GlobalHistoryRoute;
  readonly commentsRoute: CommentsRoute;
  readonly notFoundRoute: NotFoundRoute;

  #api: NazarickApi;
  #describeStore: DescribeStore | undefined;
  #itemsListStore: ItemsListStore | undefined;
  #itemStore: ItemStore | undefined;
  #itemHistoryStore: ItemHistoryStore | undefined;
  #itemCommentsStore: ItemCommentsStore | undefined;
  #searchStore: SearchStore | undefined;
  #graphStore: GraphStore | undefined;
  #globalHistoryStore: GlobalHistoryStore | undefined;
  #allCommentsStore: AllCommentsStore | undefined;
  #treeStore: TreeStore | undefined;

  constructor(options: {api: NazarickApi}) {
    this.#api = options.api;

    this.router = new Router();
    this.itemsRoute = new ItemsRoute();
    this.itemRoute = new ItemRoute();
    this.historyRoute = new HistoryRoute();
    this.searchRoute = new SearchRoute();
    this.graphRoute = new GraphRoute();
    this.globalHistoryRoute = new GlobalHistoryRoute();
    this.commentsRoute = new CommentsRoute();
    this.notFoundRoute = new NotFoundRoute();

    makeAutoObservable(this);

    // The router reads the routes in this order. The route of an item is before the route of
    // its history, because `parseLocation` of the item refuses `/items/:id/history`. The
    // route of the unknown pages is last: it accepts each location.
    this.router.registerRoute(this.historyRoute);
    this.router.registerRoute(this.itemRoute);
    this.router.registerRoute(this.searchRoute);
    this.router.registerRoute(this.graphRoute);
    this.router.registerRoute(this.globalHistoryRoute);
    this.router.registerRoute(this.commentsRoute);
    this.router.registerRoute(this.itemsRoute);
    this.router.registerRoute(this.notFoundRoute);
  }

  /** What this Nazarick knows: the kinds, the projects, the relation types. */
  get describe(): DescribeStore {
    if (!this.#describeStore) {
      this.#describeStore = new DescribeStore({api: this.#api});
    }
    return this.#describeStore;
  }

  /** The list of the items of the page `/`. */
  get itemsList(): ItemsListStore {
    if (!this.#itemsListStore) {
      this.#itemsListStore = new ItemsListStore({app: this, api: this.#api});
    }
    return this.#itemsListStore;
  }

  /** The item of the page `/items/:id`. */
  get item(): ItemStore {
    if (!this.#itemStore) {
      this.#itemStore = new ItemStore({app: this, api: this.#api});
    }
    return this.#itemStore;
  }

  /** The history of the item of the page `/items/:id/history`. */
  get itemHistory(): ItemHistoryStore {
    if (!this.#itemHistoryStore) {
      this.#itemHistoryStore = new ItemHistoryStore({app: this, api: this.#api});
    }
    return this.#itemHistoryStore;
  }

  /** The comments on the page of the item of the page `/items/:id`. */
  get itemComments(): ItemCommentsStore {
    if (!this.#itemCommentsStore) {
      this.#itemCommentsStore = new ItemCommentsStore({app: this});
    }
    return this.#itemCommentsStore;
  }

  /** The results of the page `/search`. */
  get search(): SearchStore {
    if (!this.#searchStore) {
      this.#searchStore = new SearchStore({app: this, api: this.#api});
    }
    return this.#searchStore;
  }

  /** The nodes and the arrows of the page `/graph`. */
  get graph(): GraphStore {
    if (!this.#graphStore) {
      this.#graphStore = new GraphStore({app: this, api: this.#api});
    }
    return this.#graphStore;
  }

  /** The entries of the page `/history`. */
  get globalHistory(): GlobalHistoryStore {
    if (!this.#globalHistoryStore) {
      this.#globalHistoryStore = new GlobalHistoryStore({app: this, api: this.#api});
    }
    return this.#globalHistoryStore;
  }

  /** The comments of each page that has comments, for the page `/comments`. */
  get comments(): AllCommentsStore {
    if (!this.#allCommentsStore) {
      this.#allCommentsStore = new AllCommentsStore({app: this, api: this.#api});
    }
    return this.#allCommentsStore;
  }

  /** The tree of the entries of the sidebar. */
  get tree(): TreeStore {
    if (!this.#treeStore) {
      this.#treeStore = new TreeStore({app: this, api: this.#api});
    }
    return this.#treeStore;
  }

  /**
   * Starts the application: the router listens to the browser, and the description loads.
   * Call it one time, when the root component mounts.
   */
  start(): void {
    this.router.start();
    void this.describe.load();
  }

  /** Stops the application: the router stops, and each store that exists drops its reactions. */
  dispose(): void {
    this.router.dispose();
    this.#describeStore?.dispose();
    this.#itemsListStore?.dispose();
    this.#itemStore?.dispose();
    this.#itemHistoryStore?.dispose();
    this.#itemCommentsStore?.dispose();
    this.#searchStore?.dispose();
    this.#graphStore?.dispose();
    this.#globalHistoryStore?.dispose();
    this.#allCommentsStore?.dispose();
    this.#treeStore?.dispose();
  }
}

/** Makes the root store on the API of the daemon. */
export function createAppStore(api: NazarickApi = fetchNazarickApi): AppStore {
  return new AppStore({api});
}
