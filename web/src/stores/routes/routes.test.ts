import {describe, it, expect, beforeEach, afterEach, vi} from 'vitest';
import {ItemsRoute} from './ItemsRoute.js';
import {HistoryRoute, historyHref} from './HistoryRoute.js';
import {SearchRoute, parseSearchQuery, searchInputToParams} from './SearchRoute.js';
import {CommentsRoute} from './CommentsRoute.js';
import {GlobalHistoryRoute} from './GlobalHistoryRoute.js';
import {GraphRoute} from './GraphRoute.js';
import {NotFoundRoute} from './NotFoundRoute.js';
import type {RouterLocation} from '../../lib/router/types.js';
import {serializeLocation} from '../../lib/router/location.js';

/** A location from the part of a URL after the origin. */
function locationOf(url: string): RouterLocation {
  const [pathAndSearch, hash = ''] = url.split('#');
  const [path, search = ''] = pathAndSearch!.split('?');
  return {path: path!, search: new URLSearchParams(search), hash: hash ? `#${hash}` : ''};
}

/** The URL that `toUrl` gives for the data that `parseLocation` reads in `url`. */
function roundTrip(
  route: {parseLocation(location: RouterLocation): unknown; toUrl(data: never): RouterLocation},
  url: string
): string | null {
  const data = route.parseLocation(locationOf(url));
  return data === null ? null : serializeLocation(route.toUrl(data as never));
}

beforeEach(() => {
  window.history.replaceState({}, '', '/');
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('ItemsRoute', () => {
  let route: ItemsRoute;

  beforeEach(() => {
    route = new ItemsRoute();
  });

  it('accepts the root path only', () => {
    expect(route.parseLocation(locationOf('/'))).toEqual({});
    expect(route.parseLocation(locationOf('/items/7'))).toBeNull();
    expect(route.parseLocation(locationOf('/search'))).toBeNull();
  });

  it('reads the three filters, and writes the keys that have a value', () => {
    expect(route.parseLocation(locationOf('/?kind=task&project=nazarick&status=all'))).toEqual({
      kind: 'task',
      project: 'nazarick',
      status: 'all'
    });
    expect(serializeLocation(route.toUrl({kind: 'task'}))).toBe('/?kind=task');
    expect(serializeLocation(route.toUrl({}))).toBe('/');
    expect(roundTrip(route, '/?kind=task&status=archived')).toBe('/?kind=task&status=archived');
  });

  it('refuses a status that it does not know', () => {
    expect(route.parseLocation(locationOf('/?status=bogus'))).toBeNull();
  });

  it('reads the sort, writes its key, and refuses a value that it does not know', () => {
    expect(route.parseLocation(locationOf('/?sort=tokens_desc'))).toEqual({sort: 'tokens_desc'});
    expect(route.parseLocation(locationOf('/?status=all&sort=tokens_asc'))).toEqual({
      status: 'all',
      sort: 'tokens_asc'
    });
    expect(serializeLocation(route.toUrl({sort: 'tokens_desc'}))).toBe('/?sort=tokens_desc');
    expect(roundTrip(route, '/?kind=task&sort=tokens_asc')).toBe('/?kind=task&sort=tokens_asc');
    // An absent key gives no sort: the API sorts by the last change.
    expect(route.parseLocation(locationOf('/?sort='))).toEqual({});
    expect(route.parseLocation(locationOf('/?sort=bogus'))).toBeNull();

    route.setFilter('sort', 'tokens_desc');
    expect(route.data).toEqual({sort: 'tokens_desc', replaceCounter: 1});
    // An empty value removes the sort; an unknown value removes it too.
    route.setFilter('sort', '');
    expect(route.data).toEqual({replaceCounter: 2});
    route.setFilter('sort', 'tokens_asc');
    route.setFilter('sort', 'bogus');
    expect(route.data).toEqual({replaceCounter: 4});
  });

  it('open() writes the list with no filter', () => {
    route.open();
    expect(route.data).toEqual({});
  });

  it('setFilter() sets a filter, removes it with an empty value, and grows the counter', () => {
    route.setFilter('kind', 'task');
    expect(route.data).toEqual({kind: 'task', replaceCounter: 1});

    route.setFilter('project', 'nazarick');
    expect(route.data).toEqual({kind: 'task', project: 'nazarick', replaceCounter: 2});

    route.setFilter('kind', '');
    expect(route.data).toEqual({project: 'nazarick', replaceCounter: 3});

    route.setFilter('status', 'all');
    expect(route.data).toEqual({project: 'nazarick', status: 'all', replaceCounter: 4});
  });

  it('setFilter() of a status that it does not know removes the filter', () => {
    route.setFilter('status', 'all');
    route.setFilter('status', 'bogus');
    expect(route.data).toEqual({replaceCounter: 2});
  });
});

describe('HistoryRoute', () => {
  let route: HistoryRoute;

  beforeEach(() => {
    route = new HistoryRoute();
  });

  it('accepts the history of an item only', () => {
    expect(route.parseLocation(locationOf('/items/7/history'))).toEqual({id: '7'});
    expect(route.parseLocation(locationOf('/items/memory-index/history'))).toEqual({id: 'memory-index'});
    expect(route.parseLocation(locationOf('/items/7'))).toBeNull();
    expect(route.parseLocation(locationOf('/items/7/history/x'))).toBeNull();
    expect(route.parseLocation(locationOf('/history'))).toBeNull();
  });

  it('open() writes the id', () => {
    route.open('7');
    expect(route.data).toEqual({id: '7'});
    expect(serializeLocation(route.toUrl({id: '7'}))).toBe('/items/7/history');
  });

  it('historyHref() gives the address of the history of an item', () => {
    expect(historyHref('7')).toBe('/items/7/history');
    expect(historyHref('memory-index')).toBe('/items/memory-index/history');
    expect(route.parseLocation(locationOf(historyHref('7')))).toEqual({id: '7'});
  });
});

describe('SearchRoute', () => {
  let route: SearchRoute;

  beforeEach(() => {
    route = new SearchRoute();
  });

  it('accepts the path /search only', () => {
    expect(route.parseLocation(locationOf('/search'))).toEqual({query: ''});
    expect(route.parseLocation(locationOf('/searches'))).toBeNull();
    expect(route.parseLocation(locationOf('/'))).toBeNull();
  });

  it('reads each key of the search, with the lists separated by commas', () => {
    const data = route.parseLocation(
      locationOf(
        '/search?query=workforce&kinds=task,plan&projects=nazarick&status=todo,doing&tags=a,b&mentions=@x&related_to=7&related_type=see-also&updated_after=2026-01-01&updated_before=2026-02-01&limit=20'
      )
    );

    expect(data).toEqual({
      query: 'workforce',
      kinds: ['task', 'plan'],
      projects: ['nazarick'],
      status: ['todo', 'doing'],
      tags: ['a', 'b'],
      mentions: ['@x'],
      relatedTo: 7,
      relatedType: 'see-also',
      updatedAfter: '2026-01-01',
      updatedBefore: '2026-02-01',
      limit: 20
    });
    // `URLSearchParams` writes the comma of a list as `%2C`: the daemon reads it as a comma.
    expect(roundTrip(route, '/search?query=workforce&kinds=task%2Cplan&limit=20')).toBe(
      '/search?query=workforce&kinds=task%2Cplan&limit=20'
    );
  });

  it('reads the status active and all as one text, and one other status as a list', () => {
    expect(parseSearchQuery(new URLSearchParams('status=all')).status).toBe('all');
    expect(parseSearchQuery(new URLSearchParams('status=active')).status).toBe('active');
    expect(parseSearchQuery(new URLSearchParams('status=todo')).status).toEqual(['todo']);
    expect(parseSearchQuery(new URLSearchParams('status=')).status).toBeUndefined();
  });

  it('ignores a key with no value, and a related_to or a limit that is not a positive integer', () => {
    expect(
      route.parseLocation(locationOf('/search?query=&kinds=,&related_to=x&limit=0&updated_after='))
    ).toEqual({query: ''});
    expect(route.parseLocation(locationOf('/search?related_type=see-also'))).toEqual({query: ''});
  });

  it('toUrl writes the keys that have a value', () => {
    const url = serializeLocation(
      route.toUrl({
        query: 'x',
        kinds: ['task'],
        status: 'active',
        relatedTo: 7,
        relatedType: 'see-also',
        limit: 50,
        tags: []
      })
    );
    expect(url).toBe('/search?query=x&kinds=task&status=active&related_to=7&related_type=see-also&limit=50');
    expect(serializeLocation(route.toUrl({query: ''}))).toBe('/search');
  });

  it('searchInputToParams joins the lists with commas', () => {
    expect(
      searchInputToParams({query: 'x', projects: ['a', 'b'], status: ['todo', 'doing']}).toString()
    ).toBe('query=x&projects=a%2Cb&status=todo%2Cdoing');
  });

  it('open(), submit() and updateInput()', () => {
    route.open();
    expect(route.data).toEqual({query: ''});

    route.submit({query: 'x', kinds: ['task']});
    expect(route.data).toEqual({query: 'x', kinds: ['task']});

    route.updateInput({query: 'xy'});
    expect(route.data).toEqual({query: 'xy', replaceCounter: 1});

    route.updateInput({query: 'xyz'});
    expect(route.data).toEqual({query: 'xyz', replaceCounter: 2});
  });
});

describe('GraphRoute', () => {
  let route: GraphRoute;

  beforeEach(() => {
    route = new GraphRoute();
  });

  it('accepts the path /graph only', () => {
    expect(route.parseLocation(locationOf('/graph'))).toEqual({});
    expect(route.parseLocation(locationOf('/graphs'))).toBeNull();
    expect(route.parseLocation(locationOf('/'))).toBeNull();
  });

  it('reads the four filters and writes the keys that have a value', () => {
    expect(
      roundTrip(route, '/graph?kind=task%2Cplan&status=Draft&project=nazarick&type=see-also%2Chas-plan')
    ).toBe('/graph?kind=task%2Cplan&status=Draft&project=nazarick&type=see-also%2Chas-plan');
    expect(
      route.parseLocation(locationOf('/graph?kind=task,plan&status=Draft&project=nazarick&type=see-also,has-plan'))
    ).toEqual({
      kinds: ['task', 'plan'],
      status: ['Draft'],
      project: 'nazarick',
      types: ['see-also', 'has-plan']
    });
    // `URLSearchParams` writes the comma of a list as `%2C`: the daemon reads it as a comma.
    expect(serializeLocation(route.toUrl({kinds: ['task']}))).toBe('/graph?kind=task');
    expect(serializeLocation(route.toUrl({}))).toBe('/graph');
    expect(serializeLocation(route.toUrl({kinds: [], types: []}))).toBe('/graph');
  });

  it('reads the status active and all as one text, and one other status as a list', () => {
    expect(route.parseLocation(locationOf('/graph?status=active'))!.status).toBe('active');
    expect(route.parseLocation(locationOf('/graph?status=all'))!.status).toBe('all');
    expect(route.parseLocation(locationOf('/graph?status=Draft'))!.status).toEqual(['Draft']);
    expect(route.parseLocation(locationOf('/graph?status=Draft,PR'))!.status).toEqual([
      'Draft',
      'PR'
    ]);
  });

  it('ignores a key with no value', () => {
    expect(route.parseLocation(locationOf('/graph?kind=,&status=&project=&type=,'))).toEqual({});
  });

  it('open() writes the graph with no filter', () => {
    route.open();
    expect(route.data).toEqual({});
  });

  it('setFilters() sets two filters with one growth of the counter and keeps the others', () => {
    route.open();
    route.setFilters({kinds: ['task'], status: 'active'});

    expect(route.data).toEqual({kinds: ['task'], status: 'active', replaceCounter: 1});

    route.setFilters({types: ['see-also']});
    expect(route.data).toEqual({
      kinds: ['task'],
      status: 'active',
      types: ['see-also'],
      replaceCounter: 2
    });
    // A filter with an empty value goes, and the other filters stay.
    route.setFilters({kinds: [], status: null});
    expect(route.data).toEqual({types: ['see-also'], replaceCounter: 3});
    route.setFilters({project: ''});
    expect(route.data).toEqual({types: ['see-also'], replaceCounter: 4});
    route.setFilters({types: undefined});
    expect(route.data).toEqual({replaceCounter: 5});
  });
});

describe('GlobalHistoryRoute', () => {
  let route: GlobalHistoryRoute;

  beforeEach(() => {
    route = new GlobalHistoryRoute();
  });

  it('accepts the path /history only', () => {
    expect(route.parseLocation(locationOf('/history'))).toEqual({});
    expect(route.parseLocation(locationOf('/history/x'))).toBeNull();
    expect(route.parseLocation(locationOf('/items/7/history'))).toBeNull();
  });

  it('reads the four filters', () => {
    expect(route.parseLocation(locationOf('/history?item=7&identity=bob&since=2026-01-01&limit=20'))).toEqual({
      item: 7,
      identity: 'bob',
      since: '2026-01-01',
      limit: 20
    });
    expect(route.parseLocation(locationOf('/history?item=x&limit='))).toEqual({});
    expect(roundTrip(route, '/history?identity=bob&limit=20')).toBe('/history?identity=bob&limit=20');
  });

  it('open() and setFilter()', () => {
    route.open();
    expect(route.data).toEqual({});

    route.setFilter('identity', 'bob');
    expect(route.data).toEqual({identity: 'bob', replaceCounter: 1});

    route.setFilter('limit', '50');
    expect(route.data).toEqual({identity: 'bob', limit: 50, replaceCounter: 2});

    route.setFilter('item', 7);
    expect(route.data).toEqual({identity: 'bob', limit: 50, item: 7, replaceCounter: 3});

    route.setFilter('identity', '');
    expect(route.data).toEqual({limit: 50, item: 7, replaceCounter: 4});

    route.setFilter('limit', null);
    expect(route.data).toEqual({item: 7, replaceCounter: 5});

    route.setFilter('item', 'abc');
    expect(route.data).toEqual({replaceCounter: 6});
  });
});

describe('CommentsRoute', () => {
  let route: CommentsRoute;

  beforeEach(() => {
    route = new CommentsRoute();
  });

  it('accepts the path /comments only', () => {
    expect(route.parseLocation(locationOf('/comments'))).toEqual({});
    expect(route.parseLocation(locationOf('/comments/x'))).toBeNull();
    expect(route.parseLocation(locationOf('/commentaries'))).toBeNull();
    expect(route.parseLocation(locationOf('/items/7/comments'))).toBeNull();
  });

  it('gives the path with no query string, and open() sets the data', () => {
    expect(roundTrip(route, '/comments?x=1#y')).toBe('/comments');
    expect(route.data).toBeNull();
    route.open();
    expect(route.data).toEqual({});
  });
});

describe('NotFoundRoute', () => {
  let route: NotFoundRoute;

  beforeEach(() => {
    route = new NotFoundRoute();
  });

  it('accepts each location and gives it back', () => {
    expect(route.parseLocation(locationOf('/nope?kind=task#x'))).toEqual({
      path: '/nope',
      search: 'kind=task',
      hash: '#x'
    });
    expect(route.parseLocation(locationOf('/'))).toEqual({path: '/', search: '', hash: ''});
    expect(roundTrip(route, '/nope?kind=task#x')).toBe('/nope?kind=task#x');
  });

  it('gives the location of the open page as one text', () => {
    expect(route.url).toBe('');
    route.data = {path: '/nope', search: 'kind=task', hash: '#x'};
    expect(route.url).toBe('/nope?kind=task#x');
  });
});
