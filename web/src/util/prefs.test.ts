import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import { prefKeys, readJson, readPref, removePref, writeJson, writePref } from './prefs.js';

beforeEach(() => {
  localStorage.clear();
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('readPref', () => {
  it('gives the fallback when the storage is empty', () => {
    expect(readPref('view', 'blocks')).toBe('blocks');
  });

  it('gives the value that writePref wrote', () => {
    writePref('view', 'page');
    expect(readPref('view', 'blocks')).toBe('page');
  });

  it('gives the fallback when the storage is not available', () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('SecurityError');
    });
    expect(readPref('view', 'blocks')).toBe('blocks');
  });
});

describe('writePref', () => {
  it('writes under the key nazarick.<name>', () => {
    writePref('render', 'html');
    expect(localStorage.getItem('nazarick.render')).toBe('html');
  });

  it('replaces the previous value', () => {
    writePref('view', 'page');
    writePref('view', 'blocks');
    expect(readPref('view', 'page')).toBe('blocks');
  });

  it('does nothing when the storage is not available', () => {
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('QuotaExceededError');
    });
    expect(() => writePref('view', 'page')).not.toThrow();
  });
});

describe('readJson', () => {
  const isStringList = (value: unknown): value is string[] =>
    Array.isArray(value) && value.every((item) => typeof item === 'string');

  it('gives the value that writeJson wrote', () => {
    writeJson('list', ['a', 'b']);
    expect(readJson('list', [], isStringList)).toEqual(['a', 'b']);
  });

  it('gives the fallback when the storage is empty or holds a text that is not JSON', () => {
    expect(readJson('list', [], isStringList)).toEqual([]);
    writePref('list', 'not json');
    expect(readJson('list', ['fallback'], isStringList)).toEqual(['fallback']);
  });

  it('gives the fallback when the value has another form', () => {
    writeJson('list', { a: 1 });
    expect(readJson('list', ['fallback'], isStringList)).toEqual(['fallback']);
  });
});

describe('writeJson', () => {
  it('does nothing for undefined', () => {
    writeJson('nothing', undefined);
    expect(localStorage.getItem('nazarick.nothing')).toBeNull();
  });
});

describe('removePref', () => {
  it('removes the key and does nothing when the key is absent', () => {
    writePref('view', 'page');
    removePref('view');
    expect(localStorage.getItem('nazarick.view')).toBeNull();
    expect(() => removePref('view')).not.toThrow();
  });
});

describe('prefKeys', () => {
  it('gives the names of the values that start with the prefix, without nazarick.', () => {
    writePref('view', 'page');
    writeJson('comments.7', [1]);
    writeJson('comments.18', [2]);
    writePref('commentary', 'a text that starts with the prefix of another value');
    const names = prefKeys('comments.');
    expect(names).toHaveLength(2);
    expect(new Set(names)).toEqual(new Set(['comments.7', 'comments.18']));
  });

  it('gives an empty list when no value starts with the prefix', () => {
    writePref('view', 'page');
    expect(prefKeys('comments.')).toEqual([]);
  });

  it('gives an empty list when the storage is not available', () => {
    vi.spyOn(Storage.prototype, 'length', 'get').mockImplementation(() => {
      throw new Error('SecurityError');
    });
    expect(prefKeys('comments.')).toEqual([]);
  });
});
