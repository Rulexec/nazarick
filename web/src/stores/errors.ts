/**
 * The errors of the API in the stores.
 *
 * A call of the API gives an `ApiError` when the daemon refuses it. When the daemon is not
 * reachable, `fetch` rejects with a `TypeError`. Each store keeps the message of the error
 * in its field `error`, and the `ApiError` in its field `apiError` when the error is one.
 */

import {ApiError} from '../lib/api/nazarickApi.js';

/** The message of an error, for the field `error` of a store. */
export function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** The error as an `ApiError`, or `null` when it is another error. */
export function apiErrorOf(error: unknown): ApiError | null {
  return error instanceof ApiError ? error : null;
}
