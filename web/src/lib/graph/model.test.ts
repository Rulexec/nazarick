import {describe, it, expect} from 'vitest';
import type {GraphEdge} from '../api/schemas.js';
import {
  ARROW_GAP,
  LABEL_BASELINE,
  LABEL_FONT_SIZE,
  LABEL_MAX_CHARS,
  boxOf,
  circleBoxOf,
  degreeOf,
  edgeLabelPoint,
  edgePath,
  inflateBox,
  initialPositions,
  inflationPart,
  labelOf,
  labelWidthOf,
  MAX_DEGREE,
  NODE_RADIUS,
  radiusOf,
  selfLoopPath,
  SPIRAL_STEP,
  trimSegment,
  type NodeBox
} from './model.js';

/** An arrow from the item `from` to the item `to`, of the type `see-also`. */
function edge(from: number, to: number): GraphEdge {
  return {from, to, type: 'see-also'};
}

describe('degreeOf', () => {
  it('counts the arrows of each item on its two sides, and leaves out an item that has none', () => {
    const degree = degreeOf([edge(1, 2), edge(3, 1), edge(1, 1)]);

    expect(degree.get(1)).toBe(4);
    expect(degree.get(2)).toBe(1);
    expect(degree.get(3)).toBe(1);
    expect(degree.has(4)).toBe(false);
    expect(degreeOf([]).size).toBe(0);
  });
});

describe('radiusOf', () => {
  it('is the radius of the base, and grows with the count of the relations up to the maximum', () => {
    expect(radiusOf(0)).toBe(NODE_RADIUS);
    expect(radiusOf(4)).toBe(NODE_RADIUS + 2);
    // A node with 20 arrows has the radius of a node with 12 arrows.
    expect(radiusOf(MAX_DEGREE)).toBe(NODE_RADIUS + 6);
    expect(radiusOf(20)).toBe(12);
    expect(radiusOf(-3)).toBe(NODE_RADIUS);
  });
});

describe('initialPositions', () => {
  it('puts the first point at the origin and the next ones on a spiral', () => {
    expect(initialPositions(0)).toEqual([]);
    const points = initialPositions(3);

    expect(points[0]).toEqual({x: 0, y: 0});
    // The second point is at the distance of the step from the origin.
    expect(Math.hypot(points[1]!.x, points[1]!.y)).toBeCloseTo(SPIRAL_STEP, 6);
    expect(Math.hypot(points[2]!.x, points[2]!.y)).toBeCloseTo(SPIRAL_STEP * Math.sqrt(2), 6);
    // The three points are not on one line.
    const cross =
      (points[1]!.x - points[0]!.x) * (points[2]!.y - points[0]!.y) -
      (points[1]!.y - points[0]!.y) * (points[2]!.x - points[0]!.x);
    expect(Math.abs(cross)).toBeGreaterThan(1);
    // Two calls give the same points.
    expect(initialPositions(3)).toEqual(points);
  });
});

describe('trimSegment', () => {
  it('starts on the border of the first circle and ends at the gap from the second circle', () => {
    const ends = trimSegment({x: 0, y: 0}, 6, {x: 100, y: 0}, 8, 2);

    expect(ends.from).toEqual({x: 6, y: 0});
    // 100 - 8 - 2 = 90: the end is at 90 from the start point.
    expect(ends.to).toEqual({x: 90, y: 0});
  });

  it('follows the direction of the two points', () => {
    const ends = trimSegment({x: 0, y: 0}, 0, {x: 0, y: 10}, 0, 5);

    expect(ends.from).toEqual({x: 0, y: 0});
    expect(ends.to).toEqual({x: 0, y: 5});
  });

  it('gives one point when the two items are at the same point', () => {
    expect(trimSegment({x: 3, y: 4}, 6, {x: 3, y: 4}, 6, 2)).toEqual({
      from: {x: 3, y: 4},
      to: {x: 3, y: 4}
    });
  });
});

describe('edgePath', () => {
  const positions = new Map([
    [1, {x: 0, y: 0}],
    [2, {x: 100, y: 0}]
  ]);
  const radii = new Map([
    [1, 6],
    [2, 8]
  ]);

  it('is a line from the border of one circle to the gap from the other circle', () => {
    expect(edgePath(edge(1, 2), positions, radii)).toBe(`M 6 0 L ${100 - 8 - ARROW_GAP} 0`);
  });

  it('is a loop when the relation is from an item to itself', () => {
    const path = edgePath(edge(1, 1), positions, radii);

    expect(path.startsWith('M ')).toBe(true);
    expect(path).toContain(' A 14 14 0 0 1 ');
    expect(path).toBe(selfLoopPath({x: 0, y: 0}, 6));
  });

  it('is empty when a position or a radius is missing', () => {
    expect(edgePath(edge(1, 3), positions, radii)).toBe('');
    expect(edgePath(edge(3, 1), positions, radii)).toBe('');
    expect(edgePath(edge(1, 2), positions, new Map([[1, 6]]))).toBe('');
  });
});

describe('selfLoopPath', () => {
  it('is an arc above the node, above the center on the vertical axis', () => {
    const path = selfLoopPath({x: 10, y: 20}, 6);
    const numbers = path.match(/-?\d+(?:\.\d+)?/g)!.map(Number);

    expect(path.startsWith('M ') && path.includes(' A 14 14 ')).toBe(true);
    // The start is at the angle 200 degrees and the end at 340 degrees: both above the node
    // (a smaller y), the start on the left and the end on the right.
    const [sx, sy, , , , , , ex, ey] = numbers;
    expect(sx!).toBeLessThan(10);
    expect(ex!).toBeGreaterThan(10);
    expect(sy!).toBeLessThan(20);
    expect(ey!).toBeLessThan(20);
  });
});

describe('edgeLabelPoint', () => {
  const positions = new Map([
    [1, {x: 0, y: 0}],
    [2, {x: 100, y: 40}]
  ]);

  it('is the middle of the arrow, and the origin when a position is missing', () => {
    expect(edgeLabelPoint(edge(1, 2), positions)).toEqual({x: 50, y: 20});
    expect(edgeLabelPoint(edge(1, 9), positions)).toEqual({x: 0, y: 0});
  });

  it('is above the node for a loop', () => {
    const point = edgeLabelPoint(edge(1, 1), positions);

    expect(point.x).toBe(0);
    expect(point.y).toBeLessThan(0);
  });
});

describe('labelOf', () => {
  it('gives the title, or its first characters with an ellipsis', () => {
    expect(labelOf('A short title')).toBe('A short title');
    const long = 'a'.repeat(LABEL_MAX_CHARS + 5);

    expect(labelOf(long)).toBe(`${'a'.repeat(LABEL_MAX_CHARS)}…`);
    expect(labelOf('b'.repeat(LABEL_MAX_CHARS))).toBe('b'.repeat(LABEL_MAX_CHARS));
  });
});

describe('labelWidthOf', () => {
  it('is the sum of the widths of the characters of the label', () => {
    expect(labelWidthOf('')).toBe(0);
    // `I` is 3 and `l` is 3: the narrowest characters of the table.
    expect(labelWidthOf('Il')).toBe(6);
    // `W` is 11 and `M` is 10.5: the widest.
    expect(labelWidthOf('WM')).toBe(21.5);
    // `t` is 4.5, `i` is 3, `l` is 3, and `e` is 7.
    expect(labelWidthOf('A title')).toBe(8 + 3.5 + 4.5 + 3 + 4.5 + 3 + 7);
  });

  it('gives the width of a letter to a character that the table does not have', () => {
    expect(labelWidthOf('é')).toBe(labelWidthOf('e'));
    expect(labelWidthOf('é')).toBe(7);
  });

  it('gives the width of the font to a character of a wide script', () => {
    expect(labelWidthOf('計画')).toBe(LABEL_FONT_SIZE * 2);
  });
});

describe('boxOf', () => {
  it('is the circle with its ring when the label is narrower, and the label under the circle when it is wider', () => {
    // A node with two arrows: the radius is 7, and the ring 3 more.
    const narrow = boxOf(2, 10);
    expect(narrow).toEqual({halfWidth: 10, top: -10, bottom: 7 + LABEL_BASELINE + 3});

    const wide = boxOf(2, 200);
    expect(wide).toEqual({halfWidth: 100, top: -10, bottom: 7 + LABEL_BASELINE + 3});
  });
});

describe('circleBoxOf', () => {
  it('is the square around the circle and its ring', () => {
    expect(circleBoxOf(0)).toEqual({halfWidth: 9, top: -9, bottom: 9});
    expect(circleBoxOf(4)).toEqual({halfWidth: 11, top: -11, bottom: 11});
  });
});

describe('inflateBox', () => {
  const circle = circleBoxOf(2);
  const full = boxOf(2, 200);

  it('gives the circle at the part 0, and the label at the part 1', () => {
    const box: NodeBox = {halfWidth: 0, top: 0, bottom: 0};

    inflateBox(box, circle, full, 0);
    expect(box).toEqual(circle);

    inflateBox(box, circle, full, 1);
    expect(box).toEqual(full);
  });

  it('gives a rectangle between the two at a part between 0 and 1', () => {
    const box: NodeBox = {halfWidth: 0, top: 0, bottom: 0};

    inflateBox(box, circle, full, 0.5);

    expect(box.halfWidth).toBe((10 + 100) / 2);
    expect(box.top).toBe(-10);
    expect(box.bottom).toBe((10 + full.bottom) / 2);
  });
});

describe('inflationPart', () => {
  it('is 0 up to the start and 1 from the end', () => {
    expect(inflationPart(0, 60, 150)).toBe(0);
    expect(inflationPart(60, 60, 150)).toBe(0);
    expect(inflationPart(150, 60, 150)).toBe(1);
    expect(inflationPart(400, 60, 150)).toBe(1);
  });

  it('grows from 0 to 1 between the two, slowly at the start and at the end', () => {
    const parts = Array.from({length: 91}, (_, index) => inflationPart(60 + index, 60, 150));
    for (let index = 1; index < parts.length; index++) {
      expect(parts[index]).toBeGreaterThan(parts[index - 1]!);
    }
    expect(parts[45]).toBeGreaterThan(0.49);
    expect(parts[45]).toBeLessThan(0.51);
    // The first step of the inflation moves the rectangle less than a step in the middle.
    expect(parts[1]! - parts[0]!).toBeLessThan(parts[45]! - parts[44]!);
  });
});
