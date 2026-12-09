/**
 * The simulation of the forces of the page `/graph`, with the package `d3-force`.
 *
 * The package is small, but the page loads it only when it shows a graph: the module reads
 * nothing before the first call of [`createLayout`], and Vite puts the package in a chunk of
 * its own. This is the only module that imports `d3-force`.
 *
 * The simulation runs on the timers of the package: each step (`tick`) gives new positions to
 * the nodes and calls the listener. The component writes the positions to the DOM. The
 * component stops the simulation when the graph changes and when it goes.
 *
 * The drawing has two phases.
 *
 * 1. The forces make the structure: each arrow is short, and the items that have relations are
 *    near one another. The nodes are circles there: the constraint of the collision keeps the
 *    circles apart, and the labels can be in one another.
 * 2. The rectangle of each node inflates from its circle to its label. The forces stay warm
 *    while the labels make room for one another (`ALPHA_FLOOR`), thus the arrows stay short.
 *    Then the simulation cools down as it does without the inflation.
 *
 * With the rectangles of the labels from the first step, the constraint spends the phase where
 * the forces are strong on the labels that are in one another, and the arrows end up three
 * times longer: the drawing loses its structure.
 */

import {createCollision} from './collision.js';
import {labelMeasurer} from './labelWidth.js';
import {boxOf, circleBoxOf, inflateBox, inflationPart, labelOf, labelWidthOf, type NodeBox} from './model.js';

/** A node of the simulation: the id of the item and its position. `fx` and `fy` fix the position during a drag. */
export interface LayoutNode {
  /** The id of the item. */
  id: number;
  /** The horizontal position, in the units of the stage. */
  x: number;
  /** The vertical position, in the units of the stage. */
  y: number;
  /** The horizontal position that the drag fixes, or `null` when the node is free. */
  fx: number | null;
  /** The vertical position that the drag fixes, or `null` when the node is free. */
  fy: number | null;
  /** The horizontal velocity that the simulation keeps. It is absent before the first step. */
  vx?: number;
  /** The vertical velocity that the simulation keeps. It is absent before the first step. */
  vy?: number;
}

/** A link between two nodes of the simulation, by the ids of the items. */
export interface LayoutLink {
  /** The item that starts the relation. */
  source: number;
  /** The item that the relation points to. */
  target: number;
}

/** The simulation of one graph. */
export interface Layout {
  /**
   * Fixes the node `id` at the point `(x, y)` and makes the simulation run again: the other
   * nodes move away from the node that the human drags.
   */
  drag(id: number, x: number, y: number): void;
  /** Frees the node `id`. The simulation stops when the drawing is stable again. */
  release(id: number): void;
  /** Stops the simulation for good. */
  stop(): void;
}

/** The force that pushes two nodes apart, in the units of the stage. */
const REPULSION = -300;

/**
 * The distance past which a node does not push the others, in the units of the stage. A push
 * without a limit keeps apart the items that have no relation: they take the space of the
 * others, and the drawing is large.
 */
const REPULSION_RANGE = 300;

/** The length that each arrow tends to have, in the units of the stage. */
const LINK_DISTANCE = 80;

/** The stiffness of each arrow: from 0 (free) to 1 (rigid). */
const LINK_STRENGTH = 0.3;

/**
 * The pull of the origin on each axis, from 0 (none) to 1. The pull on the horizontal axis is
 * larger: the viewport of the graph is wider than tall, and the drawing takes the shape of the
 * viewport when the ratio of the two pulls is near the ratio of its sides.
 */
const CENTER_STRENGTH_X = 0.1;
const CENTER_STRENGTH_Y = 0.07;

/**
 * The part of its velocity that a node keeps at each step. The package has 0.6. With 0.4, the
 * simulation is more stable: the nodes stop when the forces are in balance, and they do not
 * swing around that balance.
 */
const VELOCITY_DECAY = 0.4;

/** The count of steps during which the forces make the structure, before the labels inflate. */
const INFLATE_FROM = 60;

/**
 * The count of steps at which the labels are full. The inflation takes the difference between
 * the two counts.
 */
const INFLATE_TO = 150;

/**
 * The floor of the energy of the simulation (its `alpha`) during the inflation. The package
 * makes the energy go down at each step, and the forces are weak at the end: the floor keeps
 * them strong while the labels make room for one another.
 */
const ALPHA_FLOOR = 0.1;

/**
 * The empty space that the constraint keeps between two rectangles, in the units of the stage.
 * The stroke of the colour of the background around a label is 1.5 pixels on each side: the
 * space keeps the strokes of two labels apart.
 */
const COLLIDE_GAP = 6;

/**
 * The part of that space that the constraint gives up. Two rectangles that are nearer than
 * the space by less than this part are near, not in one another: the corrections stop there,
 * and do not run after the last fraction of a pixel.
 */
const COLLIDE_TOLERANCE = 1;

/**
 * The part of an overlap by which a node goes out of the node that it is in. At 1, two
 * rectangles are apart after one correction, but a chain pushes its end far: the drawing is
 * larger. At 0.6, a chain of 30 rectangles that are in one another is not resolved in one
 * step. At 0.8, the drawing is as compact as at 0.6, and the chain is resolved.
 */
const COLLIDE_RELAX = 0.8;

/**
 * The count of rounds of corrections at the most in one step. A round that moved no node ends
 * the step before that count.
 */
const COLLIDE_MAX_ROUNDS = 8;

/**
 * The count of examinations that a round can make in one step: `EXAMINATIONS_PER_NODE` by
 * node, and `EXAMINATIONS_BASE`.
 */
const EXAMINATIONS_PER_NODE = 4;
const EXAMINATIONS_BASE = 64;

/** The energy of the simulation during a drag, from 0 (at rest) to 1. */
const DRAG_ALPHA = 0.3;

/** The type of the nodes of the simulation for the package. */
type SimNode = d3.SimulationNodeDatum & {id: number};

/**
 * Makes the simulation of a graph and starts it.
 *
 * When the load of the package fails, the function gives the error of the load, and the next
 * call loads the package again.
 *
 * @param nodes - The nodes with their first positions. The simulation changes `x`, `y`, `fx`
 *   and `fy`.
 * @param links - The arrows, by the ids of the items.
 * @param titles - The title of the item of each node, in the order of `nodes`. The label of a
 *   node is its rectangle, and two labels never touch.
 * @param onTick - The listener of each step. It reads the positions in `nodes`.
 * @returns The layout of the graph.
 */
export async function createLayout(
  nodes: LayoutNode[],
  links: LayoutLink[],
  titles: readonly string[],
  onTick: () => void
): Promise<Layout> {
  const d3 = await import('d3-force');

  // The count of the arrows of each node: the radius of its circle.
  const degree = new Map<number, number>();
  for (const link of links) {
    degree.set(link.source, (degree.get(link.source) ?? 0) + 1);
    degree.set(link.target, (degree.get(link.target) ?? 0) + 1);
  }

  // The simulation reads and writes the links: it puts the nodes in place of their ids.
  const simulationLinks: d3.SimulationLinkDatum<SimNode>[] = links.map((link) => ({
    source: link.source,
    target: link.target
  }));

  const simulation = d3
    .forceSimulation<SimNode>(nodes)
    .force('charge', d3.forceManyBody<SimNode>().strength(REPULSION).distanceMax(REPULSION_RANGE))
    .force(
      'link',
      d3
        .forceLink<SimNode, d3.SimulationLinkDatum<SimNode>>(simulationLinks)
        // The key is the number of the id, and the ends of an arrow are numbers too: the
        // package looks an end up in a `Map` by its raw value. A text (`String(node.id)`)
        // gives "node not found" for each arrow.
        .id((node) => node.id)
        .distance(LINK_DISTANCE)
        .strength(LINK_STRENGTH)
    )
    .force('centerX', d3.forceX<SimNode>().strength(CENTER_STRENGTH_X))
    .force('centerY', d3.forceY<SimNode>().strength(CENTER_STRENGTH_Y))
    .velocityDecay(VELOCITY_DECAY);

  // The rectangles of the nodes. The browser measures the labels with their font; without a
  // canvas, the width is an estimate.
  const measure = labelMeasurer();
  /** The width of the label of an item: the measure of the browser, or the estimate. */
  const widthOfLabel = (title: string): number => {
    const label = labelOf(title);
    return measure?.(label) ?? labelWidthOf(label);
  };
  const full: NodeBox[] = nodes.map((node, index) => boxOf(degree.get(node.id) ?? 0, widthOfLabel(titles[index] ?? '')));
  const circles: NodeBox[] = nodes.map((node) => circleBoxOf(degree.get(node.id) ?? 0));
  const boxes: NodeBox[] = full.map((box) => ({...box}));
  const collision = createCollision(boxes, {
    gap: COLLIDE_GAP,
    tolerance: COLLIDE_TOLERANCE,
    relax: COLLIDE_RELAX,
    budget: (count) => EXAMINATIONS_PER_NODE * count + EXAMINATIONS_BASE,
    maxRounds: COLLIDE_MAX_ROUNDS
  });
  collision.initialize(nodes);

  /** The count of steps that ran. */
  let steps = 0;

  // The listener runs after each step, before the component draws. The constraint of the
  // collision is between the two.
  simulation.on('tick', () => {
    // The index of the step that ran is the count of the steps before it.
    const index = steps;
    steps += 1;
    if (index < INFLATE_TO) {
      const part = inflationPart(index, INFLATE_FROM, INFLATE_TO);
      for (let i = 0; i < nodes.length; i++) {
        inflateBox(boxes[i]!, circles[i]!, full[i]!, part);
      }
      // The next step is in the inflation: its forces stay strong.
      if (index + 1 < INFLATE_TO) {
        simulation.alpha(Math.max(simulation.alpha(), ALPHA_FLOOR));
      }
    }
    collision.apply();
    onTick();
  });

  const byId = new Map(nodes.map((node) => [node.id, node]));

  return {
    drag(id, x, y) {
      const node = byId.get(id);
      if (node === undefined) {
        return;
      }
      node.fx = x;
      node.fy = y;
      simulation.alphaTarget(DRAG_ALPHA).restart();
    },
    release(id) {
      const node = byId.get(id);
      if (node === undefined) {
        return;
      }
      node.fx = null;
      node.fy = null;
      simulation.alphaTarget(0);
    },
    stop() {
      simulation.stop();
    }
  };
}
