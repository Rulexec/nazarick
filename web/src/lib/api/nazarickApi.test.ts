import { describe, it, expect, afterEach, vi } from 'vitest';
import { ApiError, fetchNazarickApi } from './nazarickApi.js';

/** A false `fetch` that gives the status and the body, and keeps the calls. */
function stubFetch(status: number, body: unknown): string[] {
  const calls: string[] = [];
  vi.stubGlobal(
    'fetch',
    vi.fn(async (url: string) => {
      calls.push(url);
      return new Response(JSON.stringify(body), {
        status,
        headers: { 'Content-Type': 'application/json' }
      });
    })
  );
  return calls;
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('the query string of each method', () => {
  it('describe has no query', async () => {
    const calls = stubFetch(200, { version: '1' });
    await fetchNazarickApi.describe();
    expect(calls).toEqual(['/api/describe']);
  });

  it('items joins the filters that have a value', async () => {
    const calls = stubFetch(200, { items: [] });
    await fetchNazarickApi.items({ kind: 'task', project: 'nazarick', status: 'all' });
    expect(calls).toEqual(['/api/items?kind=task&project=nazarick&status=all']);
  });

  it('items has no key for an empty filter', async () => {
    const calls = stubFetch(200, { items: [] });
    await fetchNazarickApi.items({ kind: 'plan', project: '', status: undefined });
    expect(calls).toEqual(['/api/items?kind=plan']);
    await fetchNazarickApi.items({});
    expect(calls[1]).toBe('/api/items');
  });

  it('items sends the sort', async () => {
    const calls = stubFetch(200, { items: [] });
    await fetchNazarickApi.items({ sort: 'tokens_desc' });
    expect(calls).toEqual(['/api/items?sort=tokens_desc']);
  });

  it('item adds history=1 only when the caller asks for the history', async () => {
    const calls = stubFetch(200, {});
    await fetchNazarickApi.item('7', false);
    expect(calls[0]).toBe('/api/items/7');
    await fetchNazarickApi.item('memory-index', true);
    expect(calls[1]).toBe('/api/items/memory-index?history=1');
  });

  it('item encodes the id of the path', async () => {
    const calls = stubFetch(200, {});
    await fetchNazarickApi.item('a/b', false);
    expect(calls[0]).toBe('/api/items/a%2Fb');
  });

  it('itemVersion has the version in the path', async () => {
    const calls = stubFetch(200, {});
    await fetchNazarickApi.itemVersion('7', 3);
    expect(calls).toEqual(['/api/items/7/versions/3']);
  });

  it('children has the id or the slug in the path', async () => {
    const calls = stubFetch(200, { item: { id: 7 }, children: [] });
    await fetchNazarickApi.children('7');
    expect(calls[0]).toBe('/api/items/7/children');
    await fetchNazarickApi.children('memory-index');
    expect(calls[1]).toBe('/api/items/memory-index/children');
    await fetchNazarickApi.children('a/b');
    expect(calls[2]).toBe('/api/items/a%2Fb/children');
  });

  it('itemRows joins the ids with commas, and has no key without an id', async () => {
    const calls = stubFetch(200, { items: [] });
    await fetchNazarickApi.itemRows([3, 1, 22]);
    expect(calls[0]).toBe('/api/items/rows?ids=3,1,22');
    await fetchNazarickApi.itemRows([]);
    expect(calls[1]).toBe('/api/items/rows');
  });

  it('treeRoots has no argument and one path', async () => {
    const calls = stubFetch(200, {roots: [], missing: []});
    await fetchNazarickApi.treeRoots();
    expect(calls).toEqual(['/api/tree/roots']);
  });

  it('search joins the lists with commas and writes the keys of the route', async () => {
    const calls = stubFetch(200, { items: [], blocks: 0, truncated: false });
    await fetchNazarickApi.search({
      query: 'the cache',
      kinds: ['task', 'doc'],
      projects: ['nazarick'],
      status: ['Draft', 'PR'],
      tags: ['rust'],
      mentions: ['nova'],
      relatedTo: 7,
      relatedType: 'has-plan',
      updatedAfter: '2026-01-01',
      updatedBefore: '2026-12-31',
      limit: 100
    });
    const url = new URL(calls[0]!, 'http://127.0.0.1:5175');
    expect(url.pathname).toBe('/api/search');
    expect(url.searchParams.get('query')).toBe('the cache');
    expect(url.searchParams.get('kinds')).toBe('task,doc');
    expect(url.searchParams.get('projects')).toBe('nazarick');
    expect(url.searchParams.get('status')).toBe('Draft,PR');
    expect(url.searchParams.get('tags')).toBe('rust');
    expect(url.searchParams.get('mentions')).toBe('nova');
    expect(url.searchParams.get('related_to')).toBe('7');
    expect(url.searchParams.get('related_type')).toBe('has-plan');
    expect(url.searchParams.get('updated_after')).toBe('2026-01-01');
    expect(url.searchParams.get('updated_before')).toBe('2026-12-31');
    expect(url.searchParams.get('limit')).toBe('100');
  });

  it('search writes the simple statuses and the query alone', async () => {
    const calls = stubFetch(200, { items: [], blocks: 0, truncated: false });
    await fetchNazarickApi.search({ query: 'workforce', kinds: ['task'], status: 'all' });
    expect(calls[0]).toBe('/api/search?query=workforce&kinds=task&status=all');
    await fetchNazarickApi.search({ query: 'a & b', kinds: [] });
    expect(calls[1]).toBe('/api/search?query=a+%26+b');
  });

  it('history joins the filters', async () => {
    const calls = stubFetch(200, { entries: [] });
    await fetchNazarickApi.history({ item: 7, identity: 'nova', since: '2026-01-01', limit: 10 });
    expect(calls[0]).toBe('/api/history?item=7&identity=nova&since=2026-01-01&limit=10');
    await fetchNazarickApi.history({ limit: 0 });
    expect(calls[1]).toBe('/api/history?limit=0');
  });

  it('graph joins the lists with commas and writes the keys of the route', async () => {
    const calls = stubFetch(200, { nodes: [], edges: [] });
    await fetchNazarickApi.graph({
      kinds: ['task', 'plan'],
      status: ['Draft', 'PR'],
      project: 'nazarick',
      types: ['see-also', 'has-plan']
    });
    expect(calls[0]).toBe(
      '/api/graph?kind=task%2Cplan&status=Draft%2CPR&project=nazarick&type=see-also%2Chas-plan'
    );
  });

  it('graph has no key for an empty filter', async () => {
    const calls = stubFetch(200, { nodes: [], edges: [] });
    await fetchNazarickApi.graph({});
    expect(calls[0]).toBe('/api/graph');
    await fetchNazarickApi.graph({ kinds: [], project: '', types: [], status: undefined });
    expect(calls[1]).toBe('/api/graph');
    await fetchNazarickApi.graph({ kinds: ['task'], status: 'active' });
    expect(calls[2]).toBe('/api/graph?kind=task&status=active');
  });
});

describe('the answers', () => {
  it('a method gives the JSON of the body', async () => {
    stubFetch(200, { version: '0.1.0' });
    await expect(fetchNazarickApi.describe()).resolves.toEqual({ version: '0.1.0' });
  });
});

describe('an answer with a status other than 200', () => {
  it('gives an ApiError with the code, the message, the details and the field', async () => {
    stubFetch(400, {
      error: { code: 'invalid_argument', message: 'The kind is unknown.', details: { field: 'kinds' } }
    });
    const error = await fetchNazarickApi.search({ query: 'x', kinds: ['nope' as 'task'] }).catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ApiError);
    const apiError = error as ApiError;
    expect(apiError.code).toBe('invalid_argument');
    expect(apiError.message).toBe('The kind is unknown.');
    expect(apiError.details).toEqual({ field: 'kinds' });
    expect(apiError.field).toBe('kinds');
    expect(apiError).toBeInstanceOf(Error);
  });

  it('gives the field null when the details have no field', async () => {
    stubFetch(404, { error: { code: 'not_found', message: 'No such item.', details: {} } });
    const error = await fetchNazarickApi.item('9999', false).catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ApiError);
    expect((error as ApiError).field).toBeNull();
  });

  it('gives the code unknown when the body is not the shape of an error', async () => {
    stubFetch(502, '<html>Bad gateway</html>');
    const error = await fetchNazarickApi.describe().catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ApiError);
    expect((error as ApiError).code).toBe('unknown');
    expect((error as ApiError).field).toBeNull();
  });

  it('gives the code unknown when the body is a JSON object without the key error', async () => {
    stubFetch(500, { message: 'boom' });
    const error = await fetchNazarickApi.describe().catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ApiError);
    expect((error as ApiError).code).toBe('unknown');
  });
});
