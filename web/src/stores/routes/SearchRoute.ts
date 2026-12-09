import {makeAutoObservable} from 'mobx';
import type {IRouteStore, RouteData, RouterLocation} from '../../lib/router/types.js';
import {AUTO_OBSERVABLE_ANNOTATIONS} from '../../lib/router/constants.js';
import type {SearchInput, StatusFilter} from '../../lib/api/schemas.js';
import {isPath, locationOf, readList, readPositiveInteger, readText, setText} from './query.js';

/** The path of the page of the search. */
export const SEARCH_PATH = '/search';

/** The page of the search: `/search`, with the input of the search in the query string. */
export type SearchRouteData = SearchInput & RouteData;

/**
 * Reads the input of a search from the keys of a query string.
 *
 * The keys are `query`, `kinds`, `projects`, `status`, `tags`, `mentions`, `related_to`,
 * `related_type`, `updated_after`, `updated_before` and `limit`. The lists are separated by
 * commas. A key with no value is absent. The query is empty when the key `query` is absent.
 *
 * @param search - The parameters of the query string.
 * @returns The input of the search.
 */
export function parseSearchQuery(search: URLSearchParams): SearchInput {
  const input: SearchInput = {query: readText(search, 'query') ?? ''};
  const kinds = readList(search, 'kinds');
  if (kinds !== undefined) {
    input.kinds = kinds as SearchInput['kinds'];
  }
  const projects = readList(search, 'projects');
  if (projects !== undefined) {
    input.projects = projects;
  }
  const status = readList(search, 'status');
  if (status !== undefined) {
    input.status = status.length === 1 && (status[0] === 'active' || status[0] === 'all')
      ? status[0]
      : status;
  }
  const tags = readList(search, 'tags');
  if (tags !== undefined) {
    input.tags = tags;
  }
  const mentions = readList(search, 'mentions');
  if (mentions !== undefined) {
    input.mentions = mentions;
  }
  const relatedTo = readPositiveInteger(search, 'related_to');
  if (relatedTo !== undefined) {
    input.relatedTo = relatedTo;
    const relatedType = readText(search, 'related_type');
    if (relatedType !== undefined) {
      input.relatedType = relatedType;
    }
  }
  const updatedAfter = readText(search, 'updated_after');
  if (updatedAfter !== undefined) {
    input.updatedAfter = updatedAfter;
  }
  const updatedBefore = readText(search, 'updated_before');
  if (updatedBefore !== undefined) {
    input.updatedBefore = updatedBefore;
  }
  const limit = readPositiveInteger(search, 'limit');
  if (limit !== undefined) {
    input.limit = limit;
  }
  return input;
}

/**
 * Makes the query string of a search. A key with no value is absent.
 *
 * @param input - The input of the search.
 * @returns The parameters of the query string.
 */
export function searchInputToParams(input: SearchInput): URLSearchParams {
  const search = new URLSearchParams();
  setText(search, 'query', input.query);
  if (input.kinds !== undefined && input.kinds.length > 0) {
    search.set('kinds', input.kinds.join(','));
  }
  if (input.projects !== undefined && input.projects.length > 0) {
    search.set('projects', input.projects.join(','));
  }
  if (input.status !== undefined) {
    const status: StatusFilter = input.status;
    setText(search, 'status', Array.isArray(status) ? status.join(',') : status);
  }
  if (input.tags !== undefined && input.tags.length > 0) {
    search.set('tags', input.tags.join(','));
  }
  if (input.mentions !== undefined && input.mentions.length > 0) {
    search.set('mentions', input.mentions.join(','));
  }
  if (input.relatedTo !== undefined) {
    search.set('related_to', String(input.relatedTo));
  }
  setText(search, 'related_type', input.relatedType);
  setText(search, 'updated_after', input.updatedAfter);
  setText(search, 'updated_before', input.updatedBefore);
  if (input.limit !== undefined) {
    search.set('limit', String(input.limit));
  }
  return search;
}

/**
 * The route of the page of the search: `/search`.
 *
 * `open` and `submit` add an entry in the history of the browser. `updateInput` replaces
 * the URL: the page changes its URL while the human writes the query.
 */
export class SearchRoute implements IRouteStore<SearchRouteData> {
  data: SearchRouteData | null = null;

  #replaceCounter = 0;

  constructor() {
    makeAutoObservable(this, AUTO_OBSERVABLE_ANNOTATIONS);
  }

  parseLocation(location: RouterLocation): SearchRouteData | null {
    if (!isPath(SEARCH_PATH, location.path)) {
      return null;
    }
    return parseSearchQuery(location.search);
  }

  toUrl(data: SearchRouteData): RouterLocation {
    return locationOf(SEARCH_PATH, searchInputToParams(data));
  }

  /** Opens the search with an empty query. */
  open(): void {
    this.data = {query: ''};
  }

  /**
   * Runs a search. It adds an entry in the history of the browser.
   *
   * @param input - The input of the search.
   */
  submit(input: SearchInput): void {
    this.data = {...input};
  }

  /**
   * Writes the input of the search in the URL, while the human writes the query. It
   * replaces the URL.
   *
   * @param input - The input of the search.
   */
  updateInput(input: SearchInput): void {
    this.data = {...input, replaceCounter: ++this.#replaceCounter};
  }
}
