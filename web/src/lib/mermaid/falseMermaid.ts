/**
 * The false package `mermaid` of the tests.
 *
 * `mermaid` cannot render in jsdom. `src/testSetup.ts` gives this object to each `import`
 * of `mermaid` in the tests. A test sets the answers of one test on `render`
 * (`mockResolvedValue`, `mockRejectedValue`) or on `initialize`.
 */

import {vi} from 'vitest';

/** The false package: the two methods that `web/src/lib/mermaid/mermaid.ts` calls. */
export const falseMermaid = {
  initialize: vi.fn(),
  render: vi.fn()
};
