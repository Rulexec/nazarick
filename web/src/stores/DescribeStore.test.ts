import {describe, it, expect, beforeEach} from 'vitest';
import {DescribeStore} from './DescribeStore.js';
import {ApiError} from '../lib/api/nazarickApi.js';
import {createFalseApi, makeDescribe, waitFor} from './testHelpers.js';

describe('DescribeStore', () => {
  let api: ReturnType<typeof createFalseApi>;
  let store: DescribeStore;

  beforeEach(() => {
    api = createFalseApi();
    store = new DescribeStore({api});
  });

  it('starts empty', () => {
    expect(store.output).toBeNull();
    expect(store.loading).toBe(false);
    expect(store.error).toBeNull();
    expect(store.apiError).toBeNull();
    expect(store.kinds).toEqual([]);
    expect(store.projects).toEqual([]);
    expect(store.relationTypes).toEqual([]);
    expect(store.statusesOf('task')).toEqual([]);
    expect(store.kindOf('task')).toBeNull();
  });

  it('loads the description and gives the names', async () => {
    api.describe.mockResolvedValue(makeDescribe());

    store.load();

    expect(store.loading).toBe(true);
    await waitFor(() => !store.loading);

    expect(store.error).toBeNull();
    expect(store.kinds).toEqual(['task', 'memory']);
    expect(store.statusesOf('task')).toEqual(['todo', 'doing', 'done']);
    expect(store.projects).toEqual(['nazarick']);
    expect(store.relationTypes).toEqual(['see-also']);
    expect(store.kindOf('memory')?.statuses).toEqual(['active', 'archived']);
    expect(store.relationTypeOf('see-also')?.to).toEqual(['memory']);
  });

  it('keeps the message of an ApiError and the ApiError', async () => {
    api.describe.mockRejectedValue(new ApiError('internal', 'The base is not open.'));

    store.load();
    await waitFor(() => !store.loading);

    expect(store.output).toBeNull();
    expect(store.error).toBe('The base is not open.');
    expect(store.apiError?.code).toBe('internal');
  });

  it('keeps the message of a TypeError when the daemon is not reachable', async () => {
    api.describe.mockRejectedValue(new TypeError('Failed to fetch'));

    store.load();
    await waitFor(() => !store.loading);

    expect(store.error).toBe('Failed to fetch');
    expect(store.apiError).toBeNull();
  });

  it('a load after an error clears the error', async () => {
    api.describe.mockRejectedValueOnce(new Error('boom'));
    store.load();
    await waitFor(() => !store.loading);

    api.describe.mockResolvedValueOnce(makeDescribe());
    store.load();
    await waitFor(() => !store.loading);

    expect(store.error).toBeNull();
    expect(store.kinds).toEqual(['task', 'memory']);
  });
});
