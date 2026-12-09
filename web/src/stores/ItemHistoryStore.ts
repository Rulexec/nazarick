import {makeAutoObservable} from 'mobx';
import {ApiError, type NazarickApi} from '../lib/api/nazarickApi.js';
import type {ItemFull} from '../lib/api/schemas.js';
import {historyRow, historyVersions, type HistoryRow, type HistoryVersion} from '../lib/history/rows.js';
import {yieldPromise} from '../util/async.js';
import type {AppStore} from './AppStore.js';
import {apiErrorOf, errorMessage} from './errors.js';
import {routeDataReaction} from './routeDataReaction.js';
import type {HistoryRouteData} from './routes/HistoryRoute.js';

/**
 * The store of the history of an item (the page `/items/:id/history`).
 *
 * The link between the history and the URL is `app.historyRoute.data`: a data that is not
 * `null` loads the item with its history, and `null` clears it. `rows` are the entries for
 * the table of the history, and `versions` are the versions of the item.
 */
export class ItemHistoryStore {
  /** The item with its history (the answer of `/api/items/{id}?history=1`), or `null`. */
  item: ItemFull | null = null;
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

    this.#disposeReaction = routeDataReaction<HistoryRouteData>(
      this.#app.historyRoute,
      (data) => {
        void this.load(data.id);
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

  /** One row per entry of the history, the newest first. */
  get rows(): HistoryRow[] {
    return (this.item?.history ?? []).map(historyRow);
  }

  /** One row per version of the item, the newest first. */
  get versions(): HistoryVersion[] {
    return historyVersions(this.item?.history ?? []);
  }

  /**
   * Loads the item with its history.
   *
   * @param id - The digits of the id, or the slug.
   */
  *load(id: string): Generator<unknown, void, unknown> {
    const loadId = ++this.#loadCounter;
    this.loading = true;
    this.error = null;
    this.apiError = null;

    try {
      const item = yield* yieldPromise(this.#api.item(id, true));
      if (loadId !== this.#loadCounter) {
        return;
      }
      this.item = item;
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
   * Opens the history of an item. It adds an entry in the history of the browser.
   *
   * @param id - The digits of the id of the item, or its slug.
   */
  open(id: string): void {
    this.#app.historyRoute.open(id);
  }

  /** The digits of the id of the item when the store has it, else the id of the URL, or `null`. */
  #clear(): void {
    ++this.#loadCounter;
    this.item = null;
    this.loading = false;
    this.error = null;
    this.apiError = null;
  }
}
