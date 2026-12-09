import {getContext, setContext} from 'svelte';
import type {AppStore} from './stores/AppStore.js';

/**
 * The key of the root store in the context of Svelte.
 *
 * A test can give a root store with a false API to a component:
 * `render(Component, {context: new Map([[APP_STORE_KEY, app]])})`.
 */
export const APP_STORE_KEY = Symbol('appStore');

/**
 * Puts the root store in the context of Svelte. The root component calls it.
 *
 * @param store - The root store.
 */
export function setAppStore(store: AppStore): void {
  setContext(APP_STORE_KEY, store);
}

/**
 * Reads the root store from the context of Svelte. A component calls it at its top level.
 *
 * @returns The root store.
 */
export function getAppStore(): AppStore {
  return getContext<AppStore>(APP_STORE_KEY);
}
