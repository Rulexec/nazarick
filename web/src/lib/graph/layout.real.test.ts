import {describe, it, expect, vi} from 'vitest';
import {createLayout, type LayoutNode, type LayoutLink} from './layout.js';

// The real package `d3-force` in this file: `src/testSetup.ts` gives the false package to each
// test, and the false package does not resolve the arrows. The real package looks each end of
// an arrow up among the nodes by its id: a wrong key stops the simulation, and the page shows
// an error. Only the real package sees that.
vi.unmock('d3-force');

/** The first step of the simulation: the promise resolves when the listener runs one time. */
function firstTick(onTick: () => void): {promise: Promise<void>; listener: () => void} {
  let resolve!: () => void;
  const promise = new Promise<void>((done) => {
    resolve = done;
  });
  let calls = 0;
  return {
    promise,
    listener: () => {
      calls += 1;
      if (calls === 1) {
        resolve();
      }
      onTick();
    }
  };
}

describe('createLayout with the real package d3-force', () => {
  it('finds the two ends of an arrow by the number of their id, and the simulation runs', async () => {
    // The ids are numbers, as the answer of `/api/graph` gives them. The first arrow starts at
    // the item 8, as on the real base.
    const nodes: LayoutNode[] = [
      {id: 8, x: 0, y: 0, fx: null, fy: null},
      {id: 7, x: 40, y: 0, fx: null, fy: null}
    ];
    const links: LayoutLink[] = [
      {source: 8, target: 7},
      // A relation of an item with itself: the two ends have the same id.
      {source: 7, target: 7}
    ];
    const tick = firstTick(() => {});

    const layout = await createLayout(nodes, links, ['A task', 'A plan'], tick.listener);

    // The simulation gives its first step after its start.
    await tick.promise;
    layout.stop();

    expect(nodes.map((node) => node.id)).toEqual([8, 7]);
    for (const node of nodes) {
      expect(Number.isFinite(node.x)).toBe(true);
      expect(Number.isFinite(node.y)).toBe(true);
    }
  });
});
