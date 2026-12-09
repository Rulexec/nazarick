/**
 * The collision between the rectangles of the nodes, as a constraint on their positions.
 *
 * The package `d3-force` has a force of collision, for circles. A force changes the velocities
 * before the step, thus the page can draw a step where two labels are in one another, and the
 * force fights the other forces as long as the simulation runs. The constraint here runs after
 * each step of the simulation, before the listener of the page: the page never draws two
 * rectangles in one another.
 *
 * Two rectangles that overlap go apart on the axis where the overlap is the smallest, and they
 * lose the velocity with which they approach on that axis. A node that a drag fixes does not
 * move: the other node of the pair goes out of it by the whole overlap.
 *
 * A round puts the rectangles in a grid and examines a queue of nodes: all the nodes, then each
 * node that a correction moved. In the examination of a node, the node is an obstacle: the
 * other node of each pair moves by a part of the overlap, and goes back in the queue. Thus a
 * chain of rectangles that push one another resolves in one traversal of the queue. The
 * positions change in a round, thus the grid is good for one round: a new round starts when a
 * round moved a node, and the last round moved none.
 *
 * The module reads no DOM and no package. The positions change but the velocities stay small,
 * thus the drawing is stable when the simulation stops.
 */

import type {NodeBox} from './model.js';

/** A node as the constraint reads it and changes it: its position, and the position that a drag fixes. */
export interface Body {
  /** The horizontal position. */
  x: number;
  /** The vertical position. */
  y: number;
  /** The horizontal velocity, when the simulation keeps one. */
  vx?: number;
  /** The vertical velocity, when the simulation keeps one. */
  vy?: number;
  /** The horizontal position that a drag fixes, or `null` when the node is free. */
  fx: number | null;
  /** The vertical position that a drag fixes, or `null` when the node is free. */
  fy: number | null;
}

/** The options of the constraint. */
export interface CollisionOptions {
  /** The empty space that the constraint keeps between two rectangles, in the units of the stage. */
  gap: number;
  /**
   * The part of that space that the constraint gives up: two rectangles can be nearer than
   * `gap` by `tolerance`. A tolerance above 0 stops the corrections on the last fraction of a
   * pixel, where the numbers of the computer are not exact.
   */
  tolerance: number;
  /**
   * The part of an overlap by which a node goes out of the node that it is in. At 1, two
   * rectangles are apart after one correction, but a chain pushes its end far: with a smaller
   * part, the drawing is more compact.
   */
  relax: number;
  /**
   * The largest count of examinations in a round, as a function of the count of the nodes. A
   * round with a dense crowd examines a node again each time that a neighbour moves: the
   * budget keeps the cost of a step near that of the forces.
   */
  budget: (count: number) => number;
  /** The count of rounds at the most in one `apply`. */
  maxRounds: number;
}

/** The constraint on one graph. */
export interface Collision {
  /**
   * Prepares the constraint for the nodes. The function must run before the first `apply`,
   * once by graph.
   *
   * @param nodes - The nodes of the simulation. The constraint changes `x`, `y`, `vx` and `vy`.
   */
  initialize(nodes: readonly Body[]): void;
  /** Separates the rectangles. It runs after each step of the simulation. */
  apply(): void;
}

/** An offset and a span that make the key of a cell: the cells near the origin have numbers above 0. */
const KEY_OFFSET = 1_048_576;
const KEY_SPAN = 4_194_304;

/**
 * Makes the constraint for the rectangles of the nodes of a graph.
 *
 * @param boxes - The rectangle of each node, around its center, in the order of the nodes. The
 *   rectangle of a node can change between two steps (`inflateBox`): the constraint reads the
 *   rectangles at each round.
 * @param options - The options of the constraint.
 */
export function createCollision(boxes: readonly NodeBox[], options: CollisionOptions): Collision {
  const {gap, tolerance, relax, budget, maxRounds} = options;
  /** Each rectangle grows by half the gap on each side: two rectangles that touch are at the gap. */
  const half = gap / 2;
  let nodes: readonly Body[] = [];
  /** The length of the side of a cell of the grid: the longest rectangle of the graph. */
  let cellSize = 1;
  /** The queue of the nodes to examine. It is circular: a node is in it one time at the most. */
  let queue = new Int32Array(0);
  /** 1 when the node is in the queue. */
  let queued = new Uint8Array(0);
  /** 1 when the node can move on the axis: 0 when a drag fixes it on that axis. */
  let movableX = new Uint8Array(0);
  let movableY = new Uint8Array(0);
  /** The four edges of the rectangles with the half gap, at the start of a round. */
  let left = new Float64Array(0);
  let right = new Float64Array(0);
  let top = new Float64Array(0);
  let bottom = new Float64Array(0);
  /** The count of the nodes that went in the queue in a round, and the count of those that came out. */
  let pushes = 0;
  let pops = 0;

  /** Puts a node in the queue. A node that is in it already stays there. */
  function push(index: number): void {
    if (queued[index] === 1) {
      return;
    }
    queued[index] = 1;
    queue[pushes % queue.length] = index;
    pushes += 1;
  }

  /** The key of a cell of the grid: a number is faster than a text in a map. */
  function keyOf(cx: number, cy: number): number {
    return (cx + KEY_OFFSET) * KEY_SPAN + (cy + KEY_OFFSET);
  }

  /** Reads the edges of the rectangles and puts them in the grid. */
  function buildGrid(): Map<number, number[]> {
    const count = nodes.length;
    let longest = 0;
    for (let index = 0; index < count; index++) {
      const box = boxes[index]!;
      const node = nodes[index]!;
      left[index] = node.x - box.halfWidth - half;
      right[index] = node.x + box.halfWidth + half;
      top[index] = node.y + box.top - half;
      bottom[index] = node.y + box.bottom + half;
      longest = Math.max(longest, right[index]! - left[index]!, bottom[index]! - top[index]!);
    }
    // A rectangle covers two cells on an axis at the most, thus two rectangles that overlap
    // share a cell.
    cellSize = Math.max(longest, 1);
    const grid = new Map<number, number[]>();
    for (let index = 0; index < count; index++) {
      const firstColumn = Math.floor(left[index]! / cellSize);
      const lastColumn = Math.floor(right[index]! / cellSize);
      const firstRow = Math.floor(top[index]! / cellSize);
      const lastRow = Math.floor(bottom[index]! / cellSize);
      for (let cx = firstColumn; cx <= lastColumn; cx++) {
        for (let cy = firstRow; cy <= lastRow; cy++) {
          const key = keyOf(cx, cy);
          const cell = grid.get(key);
          if (cell === undefined) {
            grid.set(key, [index]);
          } else {
            cell.push(index);
          }
        }
      }
    }
    return grid;
  }

  /**
   * Examines a node: each node whose rectangle is in the rectangle of that node goes out of
   * it, and goes in the queue.
   *
   * A rectangle covers several cells of the grid. A node that shares several cells with the
   * examined node goes out of it once by cell: each correction reads the positions again.
   *
   * @returns `true` when a node moved.
   */
  function examine(grid: Map<number, number[]>, index: number): boolean {
    const box = boxes[index]!;
    const node = nodes[index]!;
    let moved = false;
    const firstColumn = Math.floor(left[index]! / cellSize);
    const lastColumn = Math.floor(right[index]! / cellSize);
    const firstRow = Math.floor(top[index]! / cellSize);
    const lastRow = Math.floor(bottom[index]! / cellSize);
    for (let cx = firstColumn; cx <= lastColumn; cx++) {
      for (let cy = firstRow; cy <= lastRow; cy++) {
        const cell = grid.get(keyOf(cx, cy));
        if (cell === undefined) {
          continue;
        }
        for (const other of cell) {
          if (other === index) {
            continue;
          }
          // The grid is of the start of the round: the overlap is read again from the positions.
          // An overlap is that of the rectangles with the gap: it is positive when the
          // rectangles are nearer than the gap on the axis.
          const otherBox = boxes[other]!;
          const otherNode = nodes[other]!;
          const overlapX =
            Math.min(node.x + box.halfWidth, otherNode.x + otherBox.halfWidth) -
            Math.max(node.x - box.halfWidth, otherNode.x - otherBox.halfWidth) +
            gap;
          const overlapY =
            Math.min(node.y + box.bottom, otherNode.y + otherBox.bottom) -
            Math.max(node.y + box.top, otherNode.y + otherBox.top) +
            gap;
          // The rectangles overlap when the two overlaps are positive. An overlap up to the
          // tolerance on one axis is no overlap: the rectangles are near, not in one another.
          if (overlapX <= tolerance || overlapY <= tolerance) {
            continue;
          }
          const canX = movableX[index] === 1 || movableX[other] === 1;
          const canY = movableY[index] === 1 || movableY[other] === 1;
          // A drag holds the two nodes.
          if (!canX && !canY) {
            continue;
          }
          // The axis with the smallest overlap needs the smallest move. When no node can move
          // on that axis, the other axis separates the two nodes.
          const alongX = overlapX < overlapY ? canX : !canY;
          // The examined node is the obstacle: the other node moves. It moves itself only when
          // the other node is fixed on the axis.
          const otherMoves = alongX ? movableX[other] === 1 : movableY[other] === 1;
          if (alongX) {
            const direction = otherNode.x > node.x ? 1 : otherNode.x < node.x ? -1 : 1;
            if (otherMoves) {
              otherNode.x += direction * overlapX * relax;
            } else {
              node.x -= direction * overlapX;
            }
            // The two nodes approach when the velocities go the same way as the direction from
            // one to the other: they keep the mean of their velocities on the axis.
            const approach = direction * ((node.vx ?? 0) - (otherNode.vx ?? 0));
            if (approach > 0) {
              const mean = ((node.vx ?? 0) + (otherNode.vx ?? 0)) / 2;
              node.vx = mean;
              otherNode.vx = mean;
            }
          } else {
            const direction = otherNode.y > node.y ? 1 : otherNode.y < node.y ? -1 : 1;
            if (otherMoves) {
              otherNode.y += direction * overlapY * relax;
            } else {
              node.y -= direction * overlapY;
            }
            const approach = direction * ((node.vy ?? 0) - (otherNode.vy ?? 0));
            if (approach > 0) {
              const mean = ((node.vy ?? 0) + (otherNode.vy ?? 0)) / 2;
              node.vy = mean;
              otherNode.vy = mean;
            }
          }
          moved = true;
          if (otherMoves) {
            push(other);
          }
        }
      }
    }
    return moved;
  }

  return {
    initialize(bodies) {
      nodes = bodies;
      const count = bodies.length;
      queue = new Int32Array(count);
      queued = new Uint8Array(count);
      movableX = new Uint8Array(count);
      movableY = new Uint8Array(count);
      left = new Float64Array(count);
      right = new Float64Array(count);
      top = new Float64Array(count);
      bottom = new Float64Array(count);
    },
    apply() {
      const count = nodes.length;
      if (count === 0) {
        return;
      }
      for (let index = 0; index < count; index++) {
        movableX[index] = nodes[index]!.fx == null ? 1 : 0;
        movableY[index] = nodes[index]!.fy == null ? 1 : 0;
      }
      const limit = budget(count);
      for (let round = 1; round <= maxRounds; round++) {
        const grid = buildGrid();
        pushes = 0;
        pops = 0;
        queued.fill(0);
        for (let index = 0; index < count; index++) {
          push(index);
        }
        let examinations = 0;
        let moved = false;
        // The nodes that a correction puts in the queue are after those that wait.
        while (pops < pushes && examinations < limit) {
          const index = queue[pops % count]!;
          pops += 1;
          examinations += 1;
          queued[index] = 0;
          if (examine(grid, index)) {
            moved = true;
          }
        }
        // The round examined each node and moved none: no rectangle is in another one.
        if (!moved) {
          return;
        }
      }
    }
  };
}
