import {makeAutoObservable} from 'mobx';
import {ApiError, type ItemsFilters, type NazarickApi} from '../lib/api/nazarickApi.js';
import type {ItemRow} from '../lib/api/schemas.js';
import {yieldPromise} from '../util/async.js';
import type {AppStore} from './AppStore.js';
import {apiErrorOf, errorMessage} from './errors.js';
import {routeDataReaction} from './routeDataReaction.js';
import type {ItemsFilterName, ItemsRouteData} from './routes/ItemsRoute.js';

/**
 * The store of the list of the items (the page `/`).
 *
 * The link between the list and the URL is `app.itemsRoute.data`: when the data changes,
 * the store loads the rows with the filters of the data; when the data is `null`, the
 * store clears the rows. The component calls `setFilter`.
 */
export class ItemsListStore {
  rows: ItemRow[] = [];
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

    this.#disposeReaction = routeDataReaction<ItemsRouteData>(
      this.#app.itemsRoute,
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

  /**
   * Loads the rows with the filters.
   *
   * @param filters - The filters of the list: `kind`, `project`, `status` and `sort`.
   */
  *load(filters: ItemsFilters): Generator<unknown, void, unknown> {
    const loadId = ++this.#loadCounter;
    this.loading = true;
    this.error = null;
    this.apiError = null;

    try {
      const response = yield* yieldPromise(this.#api.items(filters));
      if (loadId !== this.#loadCounter) {
        return;
      }
      this.rows = response.items;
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

  /**
   * Sets a filter of the list in the URL. The store loads the rows when the URL changes.
   *
   * @param name - The filter: `kind`, `project`, `status` or `sort`.
   * @param value - The value of the filter. An empty text removes the filter.
   */
  setFilter(name: ItemsFilterName, value: string): void {
    this.#app.itemsRoute.setFilter(name, value);
  }

  /** Clears the rows: the list is not the open page. */
  #clear(): void {
    ++this.#loadCounter;
    this.rows = [];
    this.loading = false;
    this.error = null;
    this.apiError = null;
  }
}

/** The filters of the API from the data of the route. The counter of the route stays out. */
function filtersOf(data: ItemsRouteData): ItemsFilters {
  return {kind: data.kind, project: data.project, status: data.status, sort: data.sort};
}
