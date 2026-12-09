import {describe, it, expect} from 'vitest';
import {
  clampScale,
  INITIAL_VIEW,
  MAX_SCALE,
  MIN_SCALE,
  panBy,
  pointOf,
  transformOf,
  wheelFactor,
  zoomAt
} from './zoom.js';

describe('clampScale', () => {
  it('puts the scale between the two limits', () => {
    expect(clampScale(0.01)).toBe(MIN_SCALE);
    expect(clampScale(1000)).toBe(MAX_SCALE);
    expect(clampScale(1.5)).toBe(1.5);
  });
});

describe('wheelFactor', () => {
  it('zooms in for a wheel up, and out for a wheel down', () => {
    expect(wheelFactor({deltaY: -100, deltaMode: 0})).toBeGreaterThan(1);
    expect(wheelFactor({deltaY: 100, deltaMode: 0})).toBeLessThan(1);
    expect(wheelFactor({deltaY: 100, deltaMode: 0})).toBeCloseTo(1 / wheelFactor({deltaY: -100, deltaMode: 0}));
    expect(wheelFactor({deltaY: 0, deltaMode: 0})).toBe(1);
  });

  it('counts a line and a page as more pixels than a pixel', () => {
    const pixel = wheelFactor({deltaY: 3, deltaMode: 0});
    expect(wheelFactor({deltaY: 3, deltaMode: 1})).toBeLessThan(pixel);
    expect(wheelFactor({deltaY: 3, deltaMode: 2})).toBeLessThan(wheelFactor({deltaY: 3, deltaMode: 1}));
  });
});

describe('zoomAt', () => {
  it('zooms around the center of the viewport', () => {
    expect(zoomAt(INITIAL_VIEW, 2, 0, 0)).toEqual({x: 0, y: 0, scale: 2});
    expect(zoomAt(INITIAL_VIEW, 0.5, 0, 0)).toEqual({x: 0, y: 0, scale: 0.5});
  });

  it('keeps the point of the cursor where it is', () => {
    const view = zoomAt(INITIAL_VIEW, 2, 100, -50);

    // The point at 100 pixels on the right of the center is the local point 100: it stays
    // at 100 pixels after the zoom. The point at 50 pixels above the center stays there.
    expect(view).toEqual({x: -100, y: 50, scale: 2});
    expect(view.x + 100 * view.scale).toBe(100);
    expect(view.y - 50 * view.scale).toBe(-50);
  });

  it('zooms from a view that is not at its start, and comes back with the inverse factor', () => {
    const first = zoomAt({x: 30, y: -10, scale: 1.5}, 1.5, 200, 80);
    expect(first).toEqual({x: 200 - 170 * 1.5, y: 80 - 90 * 1.5, scale: 2.25});

    const back = zoomAt(first, 1 / 1.5, 200, 80);
    expect(back.x).toBeCloseTo(30);
    expect(back.y).toBeCloseTo(-10);
    expect(back.scale).toBeCloseTo(1.5);
  });

  it('gives the view before when the scale is at a limit', () => {
    const smallest = zoomAt(INITIAL_VIEW, 0.001, 40, 40);
    expect(smallest.scale).toBe(MIN_SCALE);
    expect(zoomAt(smallest, 0.5, 40, 40)).toBe(smallest);

    const largest = zoomAt(INITIAL_VIEW, 1000, 40, 40);
    expect(largest.scale).toBe(MAX_SCALE);
    expect(zoomAt(largest, 2, 40, 40)).toBe(largest);
  });

  it('stops at the limit, around the point', () => {
    const view = zoomAt({x: 0, y: 0, scale: 0.2}, 0.5, 100, 0);

    // The factor is 0.5 and not 0.1 / 0.2, thus the point moves by the real ratio.
    expect(view.scale).toBe(MIN_SCALE);
    expect(view.x).toBeCloseTo(100 - 100 * 0.5);
  });
});

describe('panBy', () => {
  it('moves the stage and keeps the scale', () => {
    expect(panBy(INITIAL_VIEW, 12, -5)).toEqual({x: 12, y: -5, scale: 1});
    expect(panBy({x: 3, y: 4, scale: 2}, 1, 1)).toEqual({x: 4, y: 5, scale: 2});
  });
});

describe('transformOf', () => {
  it('writes the transform of CSS', () => {
    expect(transformOf(INITIAL_VIEW)).toBe('translate(0px, 0px) scale(1)');
    expect(transformOf({x: 1.5, y: -2, scale: 0.25})).toBe('translate(1.5px, -2px) scale(0.25)');
  });
});

describe('pointOf', () => {
  it('is the point of the stage at the center of the viewport', () => {
    expect(pointOf(INITIAL_VIEW, 0, 0)).toEqual({x: 0, y: 0});
    expect(pointOf(INITIAL_VIEW, 30, -12)).toEqual({x: 30, y: -12});
  });

  it('is the inverse of the zoom and of the move: a point of the stage stays at its place of the viewport', () => {
    const stage = {x: 40, y: -25};
    const view = panBy(zoomAt(INITIAL_VIEW, 2, 100, -50), 12, 8);
    // The point of the stage is at `center + point * scale + (x, y)` in the viewport.
    const cx = stage.x * view.scale + view.x;
    const cy = stage.y * view.scale + view.y;

    expect(pointOf(view, cx, cy).x).toBeCloseTo(stage.x);
    expect(pointOf(view, cx, cy).y).toBeCloseTo(stage.y);
  });
});
