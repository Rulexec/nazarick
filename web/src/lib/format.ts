/**
 * The pure formatting functions of the components: a time, a score, and the origin of a
 * block. The components call them in their templates; they read no store.
 */

import type {Origin} from './api/schemas.js';

/**
 * A time of the API (RFC 3339 in UTC) as the page shows it: the date and the hour in the
 * local time of the browser, for example `2026-12-02 10:00`. A text that is not a date is
 * shown as it is.
 *
 * @param iso - The time, in RFC 3339.
 * @returns The time for the page.
 */
export function formatTime(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) {
    return iso;
  }
  const pad = (n: number): string => String(n).padStart(2, '0');
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

/**
 * A score with two decimals, for example `12.50`.
 *
 * @param score - The score of a block.
 * @returns The text of the score.
 */
export function formatScore(score: number): string {
  return score.toFixed(2);
}

/**
 * The text of the origin of a block: `human`, `import: <source>`, or
 * `agent: <name> (<workspace>, <branch>)`.
 *
 * @param origin - Who wrote the block.
 * @returns The text of the origin.
 */
export function originText(origin: Origin): string {
  if ('human' in origin) {
    return 'human';
  }
  if ('import' in origin) {
    return `import: ${origin.import}`;
  }
  return `agent: ${origin.agent} (${origin.workspace}, ${origin.branch})`;
}
