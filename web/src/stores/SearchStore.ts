import {makeAutoObservable} from 'mobx';
import {ApiError, type NazarickApi} from '../lib/api/nazarickApi.js';
import type {SearchInput, SearchResults} from '../lib/api/schemas.js';
import {yieldPromise} from '../util/async.js';
import type {AppStore} from './AppStore.js';
import {apiErrorOf, errorMessage} from './errors.js';
import {routeDataReaction} from './routeDataReaction.js';
import type {SearchRouteData} from './routes/SearchRoute.js';

/**
 * The store of the search (the page `/search`).
 *
 * The link between the results and the URL is `app.searchRoute.data`: a data that is not
 * `null` runs the search, and `null` clears the results. A query with no text is not a
 * search: the page shows the form and no result.
 */
export class SearchStore {
  /** The answer of the search, or `null` when the page has no search. */
  results: SearchResults | null = null;
  loading: boolean = false;
  /** The message of the error of the last search, or `null`. */
  error: string | null = null;
  /** The error of the API when the last search failed with an `ApiError`, or `null`. */
  apiError: ApiError | null = null;

  #app: AppStore;
  #api: NazarickApi;
  /** Grows on each search: the store drops the answer of a search that is not the last. */
  #loadCounter = 0;
  #disposeReaction: (() => void) | null = null;

  constructor(options: {app: AppStore; api: NazarickApi}) {
    this.#app = options.app;
    this.#api = options.api;
    makeAutoObservable(this);

    this.#disposeReaction = routeDataReaction<SearchRouteData>(
      this.#app.searchRoute,
      (data) => {
        void this.run(inputOf(data));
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

  /**
   * Runs a search. A query with no text clears the results and does not call the API.
   *
   * @param input - The input of the search.
   */
  *run(input: SearchInput): Generator<unknown, void, unknown> {
    if (input.query.trim() === '') {
      ++this.#loadCounter;
      this.results = null;
      this.loading = false;
      this.error = null;
      this.apiError = null;
      return;
    }

    const loadId = ++this.#loadCounter;
    this.loading = true;
    this.error = null;
    this.apiError = null;

    try {
      const results = yield* yieldPromise(this.#api.search(input));
      if (loadId !== this.#loadCounter) {
        return;
      }
      this.results = results;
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

  /** Opens the search with an empty query. It adds an entry in the history of the browser. */
  open(): void {
    this.#app.searchRoute.open();
  }

  /**
   * Runs a search. It adds an entry in the history of the browser.
   *
   * @param input - The input of the search.
   */
  submit(input: SearchInput): void {
    this.#app.searchRoute.submit(input);
  }

  /**
   * Writes the input of the search in the URL. It replaces the URL.
   *
   * @param input - The input of the search.
   */
  updateInput(input: SearchInput): void {
    this.#app.searchRoute.updateInput(input);
  }

  /** Clears the results: the search is not the open page. */
  #clear(): void {
    ++this.#loadCounter;
    this.results = null;
    this.loading = false;
    this.error = null;
    this.apiError = null;
  }
}

/** The input of the search from the data of the route. The counter of the route stays out. */
function inputOf(data: SearchRouteData): SearchInput {
  const {replaceCounter: _replaceCounter, ...input} = data;
  return input;
}
