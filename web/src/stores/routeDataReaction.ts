import {action, reaction} from 'mobx';
import type {AnyRouteStore} from '../lib/router/types.js';

/**
 * The reaction of a store of the data on the data of its route.
 *
 * The reaction runs immediately. Thus the store reads the data when a component makes the
 * store after the route got its data, and on each change of the data.
 *
 * @param route - The route of the page.
 * @param onData - The store loads the data.
 * @param onClear - The store clears its data: the page is not the open page.
 * @returns The function that drops the reaction.
 */
export function routeDataReaction<Data>(
  route: AnyRouteStore,
  onData: (data: Data) => void,
  onClear: () => void
): () => void {
  return reaction(
    () => route.data as Data | null,
    action((data: Data | null) => {
      if (data === null) {
        onClear();
      } else {
        onData(data);
      }
    }),
    {fireImmediately: true}
  );
}
