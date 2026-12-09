/**
 * The route stores: one class per page of the application.
 *
 * A route store reads the URL (`parseLocation`) and makes the URL of its data (`toUrl`). Its
 * actions write `data`, and the router writes the URL. A component calls the actions of a
 * route and reads `data`; it does not write the URL.
 */

export * from './ItemsRoute.js';
export * from './ItemRoute.js';
export * from './HistoryRoute.js';
export * from './SearchRoute.js';
export * from './GraphRoute.js';
export * from './GlobalHistoryRoute.js';
export * from './CommentsRoute.js';
export * from './NotFoundRoute.js';
