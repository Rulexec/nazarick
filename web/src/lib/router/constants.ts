import type {AnnotationsMap} from 'mobx';
import type {AnyRouteStore} from './types.js';

/**
 * The annotations of `makeAutoObservable` for the route stores.
 *
 * `parseLocation` and `toUrl` read the data or the location that they take as arguments:
 * they are plain methods, and not computed values or actions. Each other member of a route
 * store is a member that MobX knows: the field `data` is observable, and the actions are
 * actions.
 */
export const AUTO_OBSERVABLE_ANNOTATIONS: AnnotationsMap<AnyRouteStore, never> = {
  parseLocation: false,
  toUrl: false
};
