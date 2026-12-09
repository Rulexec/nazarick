/**
 * The preferences of the human, in the storage of the browser.
 *
 * A preference is a text under the key `nazarick.<name>` in `localStorage`, for example
 * `nazarick.view` for the last choice of the view of an item. The storage can be empty or
 * not available (the browser refuses it, or the code runs outside a browser): `readPref`
 * then gives the fallback.
 */

/** The prefix of each key of a preference. */
const PREFIX = 'nazarick.';

/**
 * Reads the preference `name`.
 *
 * @param name - The name of the preference, without the prefix.
 * @param fallback - The value when the storage is empty or not available.
 * @returns The value of the preference, or the fallback.
 */
export function readPref(name: string, fallback: string): string {
  try {
    const value = localStorage.getItem(PREFIX + name);
    return value === null ? fallback : value;
  } catch {
    return fallback;
  }
}

/**
 * Writes the preference `name`. When the storage is not available, the call does nothing.
 *
 * @param name - The name of the preference, without the prefix.
 * @param value - The new value.
 */
export function writePref(name: string, value: string): void {
  try {
    localStorage.setItem(PREFIX + name, value);
  } catch {
    // The storage is not available: the preference stays in memory only.
  }
}

/**
 * Reads the value `name` as JSON. The storage can hold a text that is not JSON, or a value
 * of another form (a change of the code): `isValue` refuses it. The two cases give the
 * fallback.
 *
 * @param name - The name of the value, without the prefix.
 * @param fallback - The value when the storage is empty, not available, or holds another value.
 * @param isValue - The check of the value that the JSON gives.
 * @returns The value, or the fallback.
 */
export function readJson<T>(
  name: string,
  fallback: T,
  isValue: (value: unknown) => value is T
): T {
  try {
    const value: unknown = JSON.parse(readPref(name, 'null'));
    return isValue(value) ? value : fallback;
  } catch {
    return fallback;
  }
}

/**
 * Writes the value `name` as JSON. When the storage is not available, the call does nothing.
 *
 * @param name - The name of the value, without the prefix.
 * @param value - The value. `undefined` writes nothing: it has no form in JSON.
 */
export function writeJson(name: string, value: unknown): void {
  const text = JSON.stringify(value);
  if (text !== undefined) {
    writePref(name, text);
  }
}

/**
 * Removes the value `name`. When the storage is not available, the call does nothing.
 *
 * @param name - The name of the value, without the prefix.
 */
export function removePref(name: string): void {
  try {
    localStorage.removeItem(PREFIX + name);
  } catch {
    // The storage is not available: there is nothing to remove.
  }
}

/**
 * Reads the names of the values that start with `prefix`. A value that another part of
 * the code wrote under that prefix is in the list too: only the code writes the keys.
 *
 * @param prefix - The start of the names, without the prefix `nazarick.`, for example
 *   `comments.`.
 * @returns The names, without the prefix `nazarick.`, in the order of the storage. A storage
 *   that is not available gives an empty list.
 */
export function prefKeys(prefix: string): string[] {
  try {
    const keys: string[] = [];
    const start = PREFIX + prefix;
    for (let index = 0; index < localStorage.length; index += 1) {
      const key = localStorage.key(index);
      if (key !== null && key.startsWith(start)) {
        keys.push(key.slice(PREFIX.length));
      }
    }
    return keys;
  } catch {
    return [];
  }
}
