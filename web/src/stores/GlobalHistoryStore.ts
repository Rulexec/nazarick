import {makeAutoObservable} from 'mobx';
import {ApiError, type HistoryFilters, type NazarickApi} from '../lib/api/nazarickApi.js';
import type {HistoryView} from '../lib/api/schemas.js';
import {historyRow, type HistoryRow} from '../lib/history/rows.js';
import {yieldPromise} from '../util/async.js';
import type {AppStore} from './AppStore.js';
import {apiErrorOf, errorMessage} from './errors.js';
import {routeDataReaction} from './routeDataReaction.js';
import type {
  GlobalHistoryFilterName,
  GlobalHistoryFilterValue,
  GlobalHistoryRouteData
} from './routes/GlobalHistoryRoute.js';

/**
 * The store of the global history (the page `/history`): the latest entries of the base.
 *
 * The link between the entries and the URL is `app.globalHistoryRoute.data`: a data that is
 * not `null` loads the entries with the filters of the data, and `null` clears them.
 */
export class GlobalHistoryStore {
  /** The entries of the history, the newest entry first, or an empty list. */
  entries: HistoryView[] = [];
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

    this.#disposeReaction = routeDataReaction<GlobalHistoryRouteData>(
      this.#app.globalHistoryRoute,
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

  /** One row per entry, the newest first. */
  get rows(): HistoryRow[] {
    return this.entries.map(historyRow);
  }

  /**
   * Loads the entries with the filters.
   *
   * @param filters - The filters: `item`, `identity`, `since` and `limit`.
   */
  *load(filters: HistoryFilters): Generator<unknown, void, unknown> {
    const loadId = ++this.#loadCounter;
    this.loading = true;
    this.error = null;
    this.apiError = null;

    try {
      const response = yield* yieldPromise(this.#api.history(filters));
      if (loadId !== this.#loadCounter) {
        return;
      }
      this.entries = response.entries;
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

  /** Opens the global history with no filter. It adds an entry in the history of the browser. */
  open(): void {
    this.#app.globalHistoryRoute.open();
  }

  /**
   * Sets a filter of the global history in the URL. It replaces the URL.
   *
   * @param name - The filter: `item`, `identity`, `since` or `limit`.
   * @param value - The value of the filter. An empty value removes the filter.
   */
  setFilter(name: GlobalHistoryFilterName, value: GlobalHistoryFilterValue): void {
    this.#app.globalHistoryRoute.setFilter(name, value);
  }

  /** Clears the entries: the global history is not the open page. */
  #clear(): void {
    ++this.#loadCounter;
    this.entries = [];
    this.loading = false;
    this.error = null;
    this.apiError = null;
  }
}

/** The filters of the API from the data of the route. The counter of the route stays out. */
function filtersOf(data: GlobalHistoryRouteData): HistoryFilters {
  return {item: data.item, identity: data.identity, since: data.since, limit: data.limit};
}
