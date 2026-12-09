import {describe, it, expect} from 'vitest';
import {createCollision, type Body} from './collision.js';

/** A rectangle of 40 x 20 around the center of a node. */
const BOX = {halfWidth: 20, top: -10, bottom: 10};

/** The options of the constraint in the page (`layout.ts`). */
const OPTIONS = {gap: 6, tolerance: 1, relax: 0.8, budget: (count: number): number => 4 * count + 64, maxRounds: 8};

/** A free node at a point. */
function body(x: number, y: number, velocity?: {vx: number; vy: number}): Body {
  return {x, y, fx: null, fy: null, ...velocity};
}

/** Makes the constraint for the bodies, and applies it one time. */
function apply(bodies: Body[], boxes: readonly {halfWidth: number; top: number; bottom: number}[] = bodies.map(() => BOX)): void {
  const collision = createCollision(boxes, OPTIONS);
  collision.initialize(bodies);
  collision.apply();
}

/** `true` when two rectangles are nearer than the gap on the two axes: they overlap. */
function overlap(a: Body, b: Body, box = BOX): boolean {
  const overlapX = Math.min(a.x + box.halfWidth, b.x + box.halfWidth) - Math.max(a.x - box.halfWidth, b.x - box.halfWidth);
  const overlapY = Math.min(a.y + box.bottom, b.y + box.bottom) - Math.max(a.y + box.top, b.y + box.top);
  return overlapX > 0 && overlapY > 0;
}

describe('createCollision', () => {
  it('moves apart two rectangles that overlap, on the axis where the overlap is the smallest', () => {
    // The rectangles are near on the horizontal axis (5 pixels in one another), and they are
    // on the same line: they go apart horizontally.
    const a = body(0, 0);
    const b = body(35, 0);

    apply([a, b]);

    expect(overlap(a, b)).toBe(false);
    // The node on the left stays on the left, and the node on the right goes to the right.
    expect(a.x).toBeLessThanOrEqual(0);
    expect(b.x).toBeGreaterThanOrEqual(35);
    expect(a.y).toBe(0);
    expect(b.y).toBe(0);
    // The space between the rectangles is the gap, less the tolerance at the most.
    expect(b.x - a.x).toBeGreaterThanOrEqual(40 + OPTIONS.gap - OPTIONS.tolerance);
  });

  it('moves the rectangles apart on the vertical axis when the horizontal overlap is the largest', () => {
    const a = body(0, 0);
    const b = body(10, 3);

    apply([a, b]);

    expect(overlap(a, b)).toBe(false);
    expect(a.x).toBe(0);
    expect(b.x).toBe(10);
    expect(Math.abs(b.y - a.y)).toBeGreaterThanOrEqual(20 + OPTIONS.gap - OPTIONS.tolerance);
  });

  it('does not move a node that a drag fixes: the other node goes out of it', () => {
    const a: Body = {x: 0, y: 0, fx: 0, fy: 0};
    const b = body(10, 0);

    apply([a, b]);

    expect(a).toMatchObject({x: 0, y: 0});
    // The node goes under the fixed node: the rectangles are at the gap (20 for their heights,
    // and 6), less the tolerance at the most.
    expect(b.x).toBe(10);
    expect(b.y).toBeGreaterThanOrEqual(26 - OPTIONS.tolerance);
    expect(b.y).toBeLessThanOrEqual(26);
  });

  it('leaves two nodes that a drag fixes where they are', () => {
    const a: Body = {x: 0, y: 0, fx: 0, fy: 0};
    const b: Body = {x: 10, y: 0, fx: 10, fy: 0};

    apply([a, b]);

    expect(a).toMatchObject({x: 0, y: 0});
    expect(b).toMatchObject({x: 10, y: 0});
  });

  it('resolves a column of rectangles that are in one another', () => {
    const count = 30;
    const column = Array.from({length: count}, (_, index) => body(0, index * 10));

    apply(column);

    const ys = column.map((node) => node.y).sort((first, second) => first - second);
    // The height of a rectangle is 20, and the gap is 6: the column is at least 29 times 25.
    expect(ys[count - 1]! - ys[0]!).toBeGreaterThanOrEqual((count - 1) * (20 + OPTIONS.gap - OPTIONS.tolerance));
    expect(ys[count - 1]! - ys[0]!).toBeLessThan((count - 1) * (20 + OPTIONS.gap + 1));
    for (const node of column) {
      expect(node.x).toBe(0);
    }
  });

  it('takes the size of each rectangle into account', () => {
    // A long label next to a square: the label is 200 wide.
    const a = body(0, 0);
    const b = body(110, 0);

    apply([a, b], [BOX, {halfWidth: 100, top: -10, bottom: 10}]);

    expect(overlap(a, b, BOX)).toBe(false);
    // The rectangles touch when their centers are at 20 + 100 = 120: they are apart.
    expect(b.x - a.x).toBeGreaterThanOrEqual(120);
    expect(a.y).toBe(0);
    expect(b.y).toBe(0);
  });

  it('removes the velocity with which two nodes approach, and keeps a velocity that separates them', () => {
    const a = body(0, 0, {vx: 5, vy: 0});
    const b = body(35, 0, {vx: -5, vy: 0});
    apply([a, b]);
    expect(a.vx).toBe(0);
    expect(b.vx).toBe(0);

    const c = body(0, 0, {vx: -5, vy: 0});
    const d = body(35, 0, {vx: 5, vy: 0});
    apply([c, d]);
    expect(c.vx).toBe(-5);
    expect(d.vx).toBe(5);
  });

  it('does nothing when no rectangle is in another one, and when there is no node', () => {
    const a = body(0, 0);
    const b = body(80, 0);

    apply([a, b]);

    expect(a).toMatchObject({x: 0, y: 0});
    expect(b).toMatchObject({x: 80, y: 0});

    expect(() => apply([])).not.toThrow();
  });
});
