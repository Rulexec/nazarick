import {makeAutoObservable} from 'mobx';
import type {IRouteStore, RouteData, RouterLocation} from '../../lib/router/types.js';
import {AUTO_OBSERVABLE_ANNOTATIONS} from '../../lib/router/constants.js';
import type {GraphFilters} from '../../lib/api/nazarickApi.js';
import type {StatusFilter} from '../../lib/api/schemas.js';
import {isPath, locationOf, readList, readText} from './query.js';

/** The path of the page of the graph. */
export const GRAPH_PATH = '/graph';

/** The page of the graph: `/graph`, with the filters in the query string. */
export type GraphRouteData = RouteData & GraphFilters;

/**
 * Reads the filters of the graph from the keys of a query string.
 *
 * The keys are `kind`, `status`, `project` and `type`. The lists are separated by commas. A
 * key with no value is absent. The status `active` and the status `all` are one value; each
 * other status is a list. The route does not check the names: a name that the daemon does not
 * know gives the error of the API on the page.
 *
 * @param search - The parameters of the query string.
 * @returns The filters of the graph.
 */
export function parseGraphFilters(search: URLSearchParams): GraphFilters {
  const filters: GraphFilters = {};
  const kinds = readList(search, 'kind');
  if (kinds !== undefined) {
    filters.kinds = kinds;
  }
  const status = readList(search, 'status');
  if (status !== undefined) {
    filters.status = status.length === 1 && (status[0] === 'active' || status[0] === 'all')
      ? (status[0] as StatusFilter)
      : status;
  }
  const project = readText(search, 'project');
  if (project !== undefined) {
    filters.project = project;
  }
  const types = readList(search, 'type');
  if (types !== undefined) {
    filters.types = types;
  }
  return filters;
}

/**
 * Makes the query string of the page of the graph. A key with no value is absent.
 *
 * @param filters - The filters of the graph.
 * @returns The parameters of the query string.
 */
export function graphFiltersToParams(filters: GraphFilters): URLSearchParams {
  const search = new URLSearchParams();
  if (filters.kinds !== undefined && filters.kinds.length > 0) {
    search.set('kind', filters.kinds.join(','));
  }
  if (filters.status !== undefined) {
    const status: StatusFilter = filters.status;
    search.set('status', Array.isArray(status) ? status.join(',') : status);
  }
  if (filters.project !== undefined && filters.project !== '') {
    search.set('project', filters.project);
  }
  if (filters.types !== undefined && filters.types.length > 0) {
    search.set('type', filters.types.join(','));
  }
  return search;
}

/**
 * The route of the page of the graph: `/graph`.
 *
 * `open` adds an entry in the history of the browser. `setFilters` changes a detail of the
 * page: it replaces the URL.
 */
export class GraphRoute implements IRouteStore<GraphRouteData> {
  data: GraphRouteData | null = null;

  #replaceCounter = 0;

  constructor() {
    makeAutoObservable(this, AUTO_OBSERVABLE_ANNOTATIONS);
  }

  parseLocation(location: RouterLocation): GraphRouteData | null {
    if (!isPath(GRAPH_PATH, location.path)) {
      return null;
    }
    return parseGraphFilters(location.search);
  }

  toUrl(data: GraphRouteData): RouterLocation {
    return locationOf(GRAPH_PATH, graphFiltersToParams(data));
  }

  /** Opens the graph with no filter. */
  open(): void {
    this.data = {};
  }

  /**
   * Sets the filters of `changes`, and keeps the other filters. A filter of `changes` with no
   * value (an empty text, an empty list, `null` or `undefined`) is removed. The URL is
   * replaced, with one entry in the history of the browser for the group of changes.
   *
   * @param changes - The filters that change, by their name in the data of the route.
   */
  setFilters(changes: GraphFilterChanges): void {
    const data: GraphRouteData = {...this.data};
    for (const name of FILTER_NAMES) {
      if (!(name in changes)) {
        continue;
      }
      const value = changes[name];
      delete data[name];
      if (hasValue(value)) {
        data[name] = value as never;
      }
    }
    data.replaceCounter = ++this.#replaceCounter;
    this.data = data;
  }
}

/** The changes of the filters: each filter that changes, with its new value or an empty value. */
export type GraphFilterChanges = {
  [Name in keyof GraphFilters]?: GraphFilters[Name] | null;
};

/** The names of the four filters, in the order of the URL. */
const FILTER_NAMES: readonly (keyof GraphFilters)[] = ['kinds', 'status', 'project', 'types'];

/** `true` when the value of a filter is set: a text that is not empty, or a list with one name. */
function hasValue(value: GraphFilters[keyof GraphFilters] | null | undefined): boolean {
  if (value === null || value === undefined) {
    return false;
  }
  if (typeof value === 'string') {
    return value !== '';
  }
  return value.length > 0;
}
