/**
 * The arithmetic of the view of a diagram in a popup: the zoom and the move.
 *
 * The diagram is in a stage at the center of the viewport. The stage has the transform
 * `translate(x, y) scale(scale)` with the origin at its center. A point `p` of the stage
 * (from its center) is at `center + p * scale + (x, y)` in the viewport. The functions here
 * are pure: the component holds the view and calls them.
 */

/** The position and the scale of the stage. `x` and `y` are in pixels of the viewport. */
export interface View {
  x: number;
  y: number;
  scale: number;
}

/** The smallest scale: the diagram is one tenth of its width. */
export const MIN_SCALE = 0.1;

/** The largest scale: the diagram is twenty times its width. */
export const MAX_SCALE = 20;

/** The view at the start: the diagram at the width of the viewport, at its center. */
export const INITIAL_VIEW: Readonly<View> = {x: 0, y: 0, scale: 1};

/** The sensitivity of the wheel: one pixel of the wheel changes the scale by 0.15 percent. */
const WHEEL_STEP = 0.0015;

/** The pixels of one line and of one page for a wheel that counts in lines or in pages. */
const LINE_PIXELS = 16;
const PAGE_PIXELS = 100;

/** Puts the scale between the two limits. */
export function clampScale(scale: number): number {
  return Math.min(MAX_SCALE, Math.max(MIN_SCALE, scale));
}

/**
 * The factor of zoom for one event of the wheel. A wheel up (`deltaY` negative) zooms in.
 *
 * @param delta - The `deltaY` and the `deltaMode` of the event of the wheel.
 */
export function wheelFactor(delta: {deltaY: number; deltaMode: number}): number {
  const unit = delta.deltaMode === 1 ? LINE_PIXELS : delta.deltaMode === 2 ? PAGE_PIXELS : 1;
  return Math.exp(-delta.deltaY * unit * WHEEL_STEP);
}

/**
 * Zooms by `factor` around one point of the viewport: the point stays where it is.
 *
 * @param view - The view before the zoom.
 * @param factor - The factor of the scale: above 1 to zoom in.
 * @param cx - The point to keep, in pixels from the center of the viewport.
 * @param cy - The same for the vertical axis.
 * @returns The view after the zoom. It is the view before when the scale is at a limit.
 */
export function zoomAt(view: View, factor: number, cx: number, cy: number): View {
  const scale = clampScale(view.scale * factor);
  if (scale === view.scale) {
    return view;
  }
  const ratio = scale / view.scale;
  return {
    x: cx - (cx - view.x) * ratio,
    y: cy - (cy - view.y) * ratio,
    scale
  };
}

/**
 * Moves the stage.
 *
 * @param view - The view before the move.
 * @param dx - The horizontal move, in pixels.
 * @param dy - The vertical move, in pixels.
 */
export function panBy(view: View, dx: number, dy: number): View {
  return {x: view.x + dx, y: view.y + dy, scale: view.scale};
}

/**
 * The point of the stage that is at one point of the viewport. This is the inverse of the
 * transform of the stage: a drag of an element of the stage uses it to follow the pointer.
 *
 * @param view - The view.
 * @param cx - The point of the viewport, in pixels from its center.
 * @param cy - The same for the vertical axis.
 * @returns The point of the stage, in its units from its center.
 */
export function pointOf(view: View, cx: number, cy: number): {x: number; y: number} {
  return {x: (cx - view.x) / view.scale, y: (cy - view.y) / view.scale};
}

/**
 * The CSS transform of the stage.
 *
 * @param view - The view.
 */
export function transformOf(view: View): string {
  return `translate(${view.x}px, ${view.y}px) scale(${view.scale})`;
}
