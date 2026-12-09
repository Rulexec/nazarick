/**
 * The setup of the tests of the frontend.
 *
 * The package `mermaid` is false in each test: it cannot render in jsdom. The false `render`
 * gives a small SVG. A test that needs another answer sets it on `falseMermaid.render`
 * (`web/src/lib/mermaid/falseMermaid.ts`).
 *
 * The package `d3-force` is false in each test too: its simulation runs on timers. The false
 * simulation has no timer, and it counts its calls (`web/src/lib/graph/falseForce.ts`). The
 * measure of the labels in the browser is false too: jsdom has no canvas.
 */

import {afterEach, beforeEach, vi} from 'vitest';
import {falseMermaid} from './lib/mermaid/falseMermaid.js';
import {falseForce} from './lib/graph/falseForce.js';

vi.mock('mermaid', async () => {
  const {falseMermaid: mermaid} = await import('./lib/mermaid/falseMermaid.js');
  return {default: mermaid};
});

vi.mock('d3-force', async () => {
  const {falseForce} = await import('./lib/graph/falseForce.js');
  return falseForce;
});

// jsdom has no canvas: the measure of the labels of the browser gives `null` there, and the
// tests go with the estimate of `model.ts`. The mock spares the message that jsdom prints for
// each call of `getContext`.
vi.mock('./lib/graph/labelWidth.js', () => ({labelMeasurer: () => null}));

/** The SVG of the false `render` by default. The attribute has the Mermaid text. */
const FALSE_SVG = '<svg data-mermaid="false"></svg>';

beforeEach(() => {
  falseMermaid.initialize.mockClear();
  falseMermaid.render.mockReset();
  falseMermaid.render.mockResolvedValue({svg: FALSE_SVG});
  falseForce.forceManyBody.mockClear();
  falseForce.forceLink.mockClear();
  falseForce.forceX.mockClear();
  falseForce.forceY.mockClear();
  falseForce.reset();
});

afterEach(() => {
  vi.restoreAllMocks();
});
