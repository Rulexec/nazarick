/**
 * The pure functions of the drawing of the page `/graph`: the size of a node, the first
 * positions, the path of an arrow, and the label of a node.
 *
 * The functions read no store and no DOM. The origin of the coordinates is the center of the
 * stage, in its own units: the zoom and the move of the view are outside of these functions
 * (see `ForceGraph.svelte`).
 */

import type {GraphEdge} from '../api/schemas.js';

/** A point of the stage, in its units from the center. */
export interface Point {
  x: number;
  y: number;
}

/** The radius of a node that has no relation, in pixels. */
export const NODE_RADIUS = 6;

/** The radius that each relation adds to the node, in pixels. */
export const DEGREE_RADIUS = 0.5;

/** The count of relations above which the radius of a node does not grow. */
export const MAX_DEGREE = 12;

/** The width of the ring of the status around a node, in pixels. */
export const RING_WIDTH = 3;

/** The distance between the center of a node and the base line of its label, in pixels. */
export const LABEL_BASELINE = 14;

/** The distance between the circle of a node and its label, in pixels. */
export const LABEL_GAP = 5;

/** The size of the font of the labels of the nodes, in pixels (`global.css`, `.graph-node-label`). */
export const LABEL_FONT_SIZE = 12;

/** The part of the label that is under its base line (the descenders), in pixels. */
const LABEL_DESCENT = 3;

/**
 * The widths of the characters of the labels, in pixels, to half a pixel. The font is the font
 * of the labels of the page `/graph`, at `LABEL_FONT_SIZE` pixels. Each value is the measure of
 * a text of one character in Firefox, rounded to half a pixel.
 */
const CHARACTER_WIDTHS: readonly (readonly [characters: string, width: number])[] = [
  ['Iijl|', 3],
  [" !',./:;", 3.5],
  ['f', 4],
  ['()[]rt{}', 4.5],
  ['1"*-', 5.5],
  ['?`', 6],
  ['7FJTacksvxyz', 6.5],
  ['2ELY_ehnou', 7],
  ['0345689#$+<=>PSV^bdgpq~', 7.5],
  ['ABKRXZ', 8],
  ['&CD', 8.5],
  ['GHNOQUw', 9],
  ['…', 9.5],
  ['Mm', 10.5],
  ['%@W', 11]
];

/** The width of a character that `CHARACTER_WIDTHS` does not have: the width of most of the letters of the Latin script. */
const DEFAULT_CHARACTER_WIDTH = 7;

/** The first code point of the scripts whose characters take the width of the font (the scripts of East Asia). */
const WIDE_SCRIPT_START = 0x2e80;

const WIDTH_OF_CHARACTER: ReadonlyMap<string, number> = new Map(
  CHARACTER_WIDTHS.flatMap(([characters, width]) => [...characters].map((character) => [character, width]))
);

/** The count of characters of the label of a node. */
export const LABEL_MAX_CHARS = 28;

/** The distance between the first nodes of the spiral, in pixels. */
export const SPIRAL_STEP = 40;

/** The golden angle, in radians: the angle between two nodes of the spiral. */
export const GOLDEN_ANGLE = 2.399963;

/** The distance between the end of an arrow and the circle of its target, in pixels. */
export const ARROW_GAP = 2;

/** The radius of the loop of a relation of an item with itself, added to the radius of the node, in pixels. */
export const LOOP_RADIUS = 8;

/**
 * The count of the arrows of each item, on its two sides.
 *
 * @param edges - The arrows of the graph.
 * @returns The count by id of the item. An item that has no arrow is not in the map.
 */
export function degreeOf(edges: readonly GraphEdge[]): ReadonlyMap<number, number> {
  const degree = new Map<number, number>();
  for (const edge of edges) {
    degree.set(edge.from, (degree.get(edge.from) ?? 0) + 1);
    degree.set(edge.to, (degree.get(edge.to) ?? 0) + 1);
  }
  return degree;
}

/**
 * The radius of the circle of a node. It grows with the count of the relations of the item,
 * up to `MAX_DEGREE`.
 *
 * @param degree - The count of the arrows of the node.
 */
export function radiusOf(degree: number): number {
  return NODE_RADIUS + DEGREE_RADIUS * Math.min(Math.max(degree, 0), MAX_DEGREE);
}

/**
 * The width of the text of a label, in pixels: the sum of the widths of its characters.
 *
 * This is an estimate for a place with no canvas (`labelWidth.ts` measures a label with the
 * font of the browser). The sum is off by 2.4 pixels at the most on titles in the Latin script
 * on a Mac, and the constraint of the collision (`collision.ts`) keeps a space between two
 * labels that is larger than that.
 *
 * @param label - The text of a label, as `labelOf` gives it.
 */
export function labelWidthOf(label: string): number {
  let width = 0;
  for (const character of label) {
    const measured = WIDTH_OF_CHARACTER.get(character);
    if (measured !== undefined) {
      width += measured;
    } else {
      // A character of a script that is not in the table has the width of the font when it is
      // wide, and the width of a letter otherwise.
      width += (character.codePointAt(0) ?? 0) >= WIDE_SCRIPT_START ? LABEL_FONT_SIZE : DEFAULT_CHARACTER_WIDTH;
    }
  }
  return width;
}

/**
 * The rectangle of a node, around the center of its circle. The layout keeps two nodes apart
 * when their rectangles meet.
 */
export interface NodeBox {
  /** The half of the width: the rectangle goes from `-halfWidth` to `halfWidth`. */
  halfWidth: number;
  /** The edge at the top: a distance from the center, negative (upwards). */
  top: number;
  /** The edge at the bottom: a distance from the center, positive (downwards). */
  bottom: number;
}

/**
 * The rectangle of a node with its label: the circle, its ring, and the text of the label under
 * the circle.
 *
 * @param degree - The count of the arrows of the node.
 * @param labelWidth - The width of the text of the label, in pixels.
 */
export function boxOf(degree: number, labelWidth: number): NodeBox {
  const radius = radiusOf(degree);
  return {
    halfWidth: Math.max(radius + RING_WIDTH, labelWidth / 2),
    top: -(radius + RING_WIDTH),
    bottom: radius + LABEL_BASELINE + LABEL_DESCENT
  };
}

/**
 * The square around the circle of a node and its ring. It is the rectangle of the node before
 * the inflation of its label.
 *
 * @param degree - The count of the arrows of the node.
 */
export function circleBoxOf(degree: number): NodeBox {
  const radius = radiusOf(degree) + RING_WIDTH;
  return {halfWidth: radius, top: -radius, bottom: radius};
}

/**
 * Sets the rectangle of a node at a part of the inflation of its label: `circle` at the part 0,
 * `full` at the part 1.
 *
 * @param box - The rectangle that changes.
 * @param circle - The square around the circle of the node.
 * @param full - The rectangle of the node with its label.
 * @param part - The part of the inflation, from 0 to 1.
 */
export function inflateBox(box: NodeBox, circle: NodeBox, full: NodeBox, part: number): void {
  box.halfWidth = circle.halfWidth + (full.halfWidth - circle.halfWidth) * part;
  box.top = circle.top + (full.top - circle.top) * part;
  box.bottom = circle.bottom + (full.bottom - circle.bottom) * part;
}

/**
 * The part of the inflation of the labels at a step of the simulation: 0 up to the step `from`,
 * 1 from the step `to`. Between the two, the part grows with an ease: it changes slowly at the
 * start and at the end, thus the labels make room at a steady pace.
 *
 * @param step - The index of the step: 0 for the first step.
 * @param from - The index of the first step at which the labels start to inflate.
 * @param to - The index of the first step at which the labels are full.
 */
export function inflationPart(step: number, from: number, to: number): number {
  const t = (step - from) / (to - from);
  if (t <= 0) {
    return 0;
  }
  if (t >= 1) {
    return 1;
  }
  return t * t * (3 - 2 * t);
}

/**
 * The first positions of the nodes: a spiral around the origin. Two calls with the same count
 * give the same points.
 *
 * @param count - The count of the nodes.
 */
export function initialPositions(count: number): Point[] {
  const points: Point[] = [];
  for (let index = 0; index < count; index++) {
    const angle = index * GOLDEN_ANGLE;
    const distance = SPIRAL_STEP * Math.sqrt(index);
    points.push({x: distance * Math.cos(angle), y: distance * Math.sin(angle)});
  }
  return points;
}

/**
 * The two ends of the arrow from the item at `a` to the item at `b`. The start is on the
 * border of the circle of `a`. The end is at the distance `gap` from the border of the circle
 * of `b`: the head of the arrow is there.
 *
 * When the two items are at the same point, the two ends are that point.
 *
 * @param a - The center of the from item.
 * @param ra - The radius of the from item.
 * @param b - The center of the to item.
 * @param rb - The radius of the to item.
 * @param gap - The distance between the end of the arrow and the circle of the to item.
 */
export function trimSegment(
  a: Point,
  ra: number,
  b: Point,
  rb: number,
  gap: number
): {from: Point; to: Point} {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const length = Math.hypot(dx, dy);
  if (length === 0) {
    return {from: a, to: a};
  }
  const ux = dx / length;
  const uy = dy / length;
  return {
    from: {x: a.x + ux * ra, y: a.y + uy * ra},
    to: {x: b.x - ux * (rb + gap), y: b.y - uy * (rb + gap)}
  };
}

/** The degrees of the loop of a relation of an item with itself: the part of the circle that the loop covers, above the node. */
const LOOP_START_DEGREES = 200;
const LOOP_END_DEGREES = 340;

/**
 * The path of the loop of a relation of an item with itself: an arc of a circle around the
 * node, above it. The end of the path is at the top right of the node.
 *
 * @param center - The center of the item.
 * @param radius - The radius of the circle of the item.
 */
export function selfLoopPath(center: Point, radius: number): string {
  const loop = radius + LOOP_RADIUS;
  const start = (LOOP_START_DEGREES * Math.PI) / 180;
  const end = (LOOP_END_DEGREES * Math.PI) / 180;
  const sx = center.x + loop * Math.cos(start);
  const sy = center.y + loop * Math.sin(start);
  const ex = center.x + loop * Math.cos(end);
  const ey = center.y + loop * Math.sin(end);
  // The sweep is in the direction of the angles that grow: in SVG, that passes above the node.
  return `M ${sx} ${sy} A ${loop} ${loop} 0 0 1 ${ex} ${ey}`;
}

/**
 * The attribute `d` of the path of an arrow. A relation of an item with itself is a loop
 * above the node.
 *
 * @param edge - The arrow.
 * @param positions - The center of each item by id.
 * @param radii - The radius of the circle of each item by id.
 * @returns The path, or an empty text when a position or a radius is missing.
 */
export function edgePath(
  edge: GraphEdge,
  positions: ReadonlyMap<number, Point>,
  radii: ReadonlyMap<number, number>
): string {
  const a = positions.get(edge.from);
  const b = positions.get(edge.to);
  const ra = radii.get(edge.from);
  const rb = radii.get(edge.to);
  if (a === undefined || b === undefined || ra === undefined || rb === undefined) {
    return '';
  }
  if (edge.from === edge.to) {
    return selfLoopPath(a, ra);
  }
  const ends = trimSegment(a, ra, b, rb, ARROW_GAP);
  return `M ${ends.from.x} ${ends.from.y} L ${ends.to.x} ${ends.to.y}`;
}

/**
 * The point of the label of an arrow: the middle of the arrow. For a loop, the point is above
 * the loop.
 *
 * @param edge - The arrow.
 * @param positions - The center of each item by id.
 * @returns The point, or the origin when a position is missing.
 */
export function edgeLabelPoint(edge: GraphEdge, positions: ReadonlyMap<number, Point>): Point {
  const a = positions.get(edge.from);
  const b = positions.get(edge.to);
  if (a === undefined || b === undefined) {
    return {x: 0, y: 0};
  }
  if (edge.from === edge.to) {
    return {x: a.x, y: a.y - LOOP_RADIUS - LABEL_GAP};
  }
  return {x: (a.x + b.x) / 2, y: (a.y + b.y) / 2};
}

/**
 * The label of a node: the title, or its first characters with an ellipsis.
 *
 * @param title - The title of the item.
 */
export function labelOf(title: string): string {
  if (title.length <= LABEL_MAX_CHARS) {
    return title;
  }
  return `${title.slice(0, LABEL_MAX_CHARS)}…`;
}
