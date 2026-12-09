import {describe, it, expect, vi, afterEach} from 'vitest';
import {createLayout, type LayoutNode, type LayoutLink} from './layout.js';
import {boxOf, initialPositions, labelOf, labelWidthOf, type NodeBox} from './model.js';

// The steps of the real simulation, on the false timers of the test. The file is on its own:
// the package of timers of `d3-force` keeps one state for the module, and a wake-up that a
// real timer of another test leaves pending stops the timers of this one.
vi.unmock('d3-force');

// The package of timers takes the animation frames of the window at its load, and keeps them.
// jsdom gives its animation frames on a clock of its own, which the false timers of a test do
// not drive. Without `requestAnimationFrame`, the package waits with `setTimeout` at each
// step: the test gives the steps in turn.
delete (window as {requestAnimationFrame?: unknown}).requestAnimationFrame;

/** `true` when two rectangles are in one another. */
function boxesOverlap(a: NodeBox, b: NodeBox, ax: number, ay: number, bx: number, by: number): boolean {
  const overlapX = Math.min(ax + a.halfWidth, bx + b.halfWidth) - Math.max(ax - a.halfWidth, bx - b.halfWidth);
  const overlapY = Math.min(ay + a.bottom, by + b.bottom) - Math.max(ay + a.top, by + b.top);
  return overlapX > 0 && overlapY > 0;
}

describe('the steps of the simulation with the real package d3-force', () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it('keeps the labels apart at each step after their inflation, and stops by itself', async () => {
    // The false timers are on before the package loads: it waits with them.
    vi.useFakeTimers();
    const count = 24;
    const titles = Array.from({length: count}, (_, index) => `Item ${index} with a label that is long enough to meet the labels of the other nodes`);
    const nodes: LayoutNode[] = initialPositions(count).map((point, index) => ({
      id: index,
      x: point.x,
      y: point.y,
      fx: null,
      fy: null
    }));
    // Each node has an arrow to another node: the arrows make a structure that is not a line.
    const links: LayoutLink[] = Array.from({length: count}, (_, index) => ({source: index, target: (index * 7 + 3) % count}));
    const degree = new Map<number, number>();
    for (const link of links) {
      degree.set(link.source, (degree.get(link.source) ?? 0) + 1);
      degree.set(link.target, (degree.get(link.target) ?? 0) + 1);
    }
    const boxes = titles.map((title, index) => boxOf(degree.get(index) ?? 0, labelWidthOf(labelOf(title))));
    /** The mean length of the arrows. */
    const lengthOfArrows = (): number => {
      let sum = 0;
      for (const link of links) {
        const from = nodes[link.source]!;
        const to = nodes[link.target]!;
        sum += Math.hypot(from.x - to.x, from.y - to.y);
      }
      return sum / links.length;
    };
    const lengthAtStart = lengthOfArrows();
    let steps = 0;
    /** The count of steps from the 200th at which two labels are in one another. */
    let stepsWithOverlap = 0;

    const layout = await createLayout(nodes, links, titles, () => {
      steps += 1;
      if (steps < 200) {
        return;
      }
      for (let a = 0; a < count; a++) {
        for (let b = a + 1; b < count; b++) {
          if (boxesOverlap(boxes[a]!, boxes[b]!, nodes[a]!.x, nodes[a]!.y, nodes[b]!.x, nodes[b]!.y)) {
            stepsWithOverlap += 1;
            return;
          }
        }
      }
    });

    // The simulation stops when its energy is low, before 500 steps: the steps after that do
    // nothing.
    for (let index = 0; index < 500; index++) {
      vi.advanceTimersToNextTimer();
    }
    layout.stop();

    expect(steps).toBeGreaterThan(200);
    expect(steps).toBeLessThan(500);
    expect(stepsWithOverlap).toBe(0);
    for (const node of nodes) {
      expect(Number.isFinite(node.x)).toBe(true);
      expect(Number.isFinite(node.y)).toBe(true);
    }
    // The forces made a structure: the arrows are shorter at the end than at the start.
    expect(lengthOfArrows()).toBeLessThan(lengthAtStart);
  });
});
