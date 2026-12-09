import {describe, it, expect, beforeEach} from 'vitest';
import {falseForce} from './falseForce.js';
import {createLayout, type LayoutNode, type LayoutLink} from './layout.js';
import {circleBoxOf, type NodeBox} from './model.js';

/** Three nodes near the origin, with no fixed position: their circles are in one another. */
function nodes(): LayoutNode[] {
  return [
    {id: 7, x: 0, y: 0, fx: null, fy: null},
    {id: 8, x: 10, y: 0, fx: null, fy: null},
    {id: 9, x: 0, y: 10, fx: null, fy: null}
  ];
}

/** The title of each node: short labels, narrower than the circles. */
const TITLES = ['A task', 'A plan', 'A note'];

/** Two arrows between the three nodes: the first node has two, the others one. */
const LINKS: LayoutLink[] = [
  {source: 7, target: 8},
  {source: 7, target: 9}
];

/** The half of the width of the square of the circle of each node of the test, by its count of arrows. */
const CIRCLES: NodeBox[] = [circleBoxOf(2), circleBoxOf(1), circleBoxOf(1)];

/** `true` when the squares of the circles of the two nodes are in one another. */
function circlesOverlap(nodes: LayoutNode[], a: number, b: number): boolean {
  const first = nodes[a]!;
  const second = nodes[b]!;
  return (
    Math.abs(first.x - second.x) < CIRCLES[a]!.halfWidth + CIRCLES[b]!.halfWidth &&
    Math.abs(first.y - second.y) < CIRCLES[a]!.halfWidth + CIRCLES[b]!.halfWidth
  );
}

describe('createLayout', () => {
  beforeEach(() => {
    falseForce.reset();
  });

  it('makes one simulation with the repulsion, the arrows and the two pulls, and the listener runs at the first step', async () => {
    const ownNodes = nodes();
    const ticks: number[] = [];
    const onTick = (): void => {
      // The listener reads the positions of the nodes.
      ticks.push(ownNodes[0]!.x);
    };

    const layout = await createLayout(ownNodes, LINKS, TITLES, onTick);

    expect(layout).toBeDefined();
    expect(falseForce.simulations).toBe(1);
    expect(falseForce.forceManyBody).toHaveBeenCalledTimes(1);
    expect(falseForce.forceLink).toHaveBeenCalledTimes(1);
    expect(falseForce.forceX).toHaveBeenCalledTimes(1);
    expect(falseForce.forceY).toHaveBeenCalledTimes(1);
    // The real simulation gives its first step a moment after its start: the listener ran
    // one time.
    expect(ticks).toHaveLength(1);
    // During the first steps the rectangle of a node is its circle, and the constraint keeps
    // the circles apart. The node 8 went to the right of the node 7, on the same line, and
    // the node 9 went under the node 7, in the same column: the axis of the smallest overlap.
    expect(ownNodes[1]!.y).toBe(1);
    expect(ownNodes[1]!.x).toBeGreaterThan(11);
    expect(ownNodes[2]!.x).toBe(1);
    expect(ownNodes[2]!.y).toBeGreaterThan(11);
    expect(circlesOverlap(ownNodes, 0, 1)).toBe(false);
    expect(circlesOverlap(ownNodes, 0, 2)).toBe(false);
    expect(circlesOverlap(ownNodes, 1, 2)).toBe(false);
    // The next step is in the inflation of the labels: the layout keeps the energy of the
    // simulation at its floor for that step.
    expect(falseForce.alpha).toBe(0.1);
  });

  it('fixes a node during a drag, and frees it at the release', async () => {
    const ownNodes = nodes();
    const layout = await createLayout(ownNodes, LINKS, TITLES, () => {});

    layout.drag(8, 120, -30);

    // The node is fixed at the pointer, and the simulation runs again: one step more, which
    // puts the node at the pointer.
    expect(ownNodes[1]).toMatchObject({fx: 120, fy: -30, x: 120, y: -30});
    expect(falseForce.ticks).toBe(2);
    expect(falseForce.alphaTargets).toBe(1);

    layout.release(8);

    expect(ownNodes[1]).toMatchObject({fx: null, fy: null});
    expect(falseForce.alphaTargets).toBe(2);
  });

  it('ignores a drag and a release of a node that the graph does not have, and stops', async () => {
    const ownNodes = nodes();
    const layout = await createLayout(ownNodes, [], TITLES, () => {});

    layout.drag(999, 1, 1);
    layout.release(999);
    expect(falseForce.alphaTargets).toBe(0);
    expect(falseForce.ticks).toBe(1);

    layout.stop();
    expect(falseForce.stops).toBe(1);
  });
});
