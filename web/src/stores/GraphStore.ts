import {makeAutoObservable} from 'mobx';
import {ApiError, type GraphFilters, type NazarickApi} from '../lib/api/nazarickApi.js';
import type {GraphResponse} from '../lib/api/schemas.js';
import {yieldPromise} from '../util/async.js';
import type {AppStore} from './AppStore.js';
import {apiErrorOf, errorMessage} from './errors.js';
import {routeDataReaction} from './routeDataReaction.js';
import type {GraphFilterChanges, GraphRouteData} from './routes/GraphRoute.js';

/**
 * The store of the graph (the page `/graph`).
 *
 * The link between the graph and the URL is `app.graphRoute.data`: a data that is not `null`
 * loads the graph with its filters, and `null` clears the graph. The filters are in the URL
 * only: the store keeps no copy of them.
 */
export class GraphStore {
  /** The answer of `/api/graph`, or `null` when the page has no graph. */
  graph: GraphResponse | null = null;
  loading: boolean = false;
  /** The message of the error of the last load, or `null`. */
  error: string | null = null;
  /** The error of the API when the last load failed with an `ApiError`, or `null`. */
  apiError: ApiError | null = null;

  #app: AppStore;
  #api: NazarickApi;
  /** Grows on each load: the store drops the answer of a load that is not the last. */
  #loadCounter = 0;
  #disposeReaction: (() => void) | null = null;

  constructor(options: {app: AppStore; api: NazarickApi}) {
    this.#app = options.app;
    this.#api = options.api;
    makeAutoObservable(this);

    this.#disposeReaction = routeDataReaction<GraphRouteData>(
      this.#app.graphRoute,
      (data) => {
        void this.load(filtersOf(data));
      },
      () => this.#clear()
    );
  }

  /** Drops the reaction on the route. */
  dispose(): void {
    this.#disposeReaction?.();
    this.#disposeReaction = null;
    ++this.#loadCounter;
  }

  /** The name of the bad argument of the last `ApiError`, or `null`. */
  get fieldError(): string | null {
    return this.apiError?.field ?? null;
  }

  /** Opens the graph with no filter. It adds an entry in the history of the browser. */
  open(): void {
    this.#app.graphRoute.open();
  }

  /**
   * Sets filters of the graph. It replaces the URL.
   *
   * @param changes - The filters that change. An empty value removes the filter.
   */
  setFilters(changes: GraphFilterChanges): void {
    this.#app.graphRoute.setFilters(changes);
  }

  /**
   * Loads the graph with the filters `filters`. A load that is not the last changes nothing.
   *
   * @param filters - The filters of the route.
   */
  *load(filters: GraphFilters): Generator<unknown, void, unknown> {
    const loadId = ++this.#loadCounter;
    this.loading = true;
    this.error = null;
    this.apiError = null;

    try {
      const graph = yield* yieldPromise(this.#api.graph(filters));
      if (loadId !== this.#loadCounter) {
        return;
      }
      this.graph = graph;
    } catch (error) {
      if (loadId !== this.#loadCounter) {
        return;
      }
      this.error = errorMessage(error);
      this.apiError = apiErrorOf(error);
    } finally {
      if (loadId === this.#loadCounter) {
        this.loading = false;
      }
    }
  }

  /** Clears the graph: the page is not the open page. */
  #clear(): void {
    ++this.#loadCounter;
    this.graph = null;
    this.loading = false;
    this.error = null;
    this.apiError = null;
  }
}

/** The filters from the data of the route. The counter of the route stays out. */
function filtersOf(data: GraphRouteData): GraphFilters {
  const {replaceCounter: _replaceCounter, ...filters} = data;
  return filters;
}
