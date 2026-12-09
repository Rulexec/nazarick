/**
 * The vertical position of the popup of a comment in the window.
 *
 * The popup opens under the selection or the highlight. When its bottom would be below the
 * window, it opens above: a selection at the end of the page must not put the buttons of the
 * popup out of the window.
 */

/** The distance between the popup and the top or the bottom of the window, in pixels. */
export const POPUP_MARGIN = 8;

/**
 * The distance from the top of the window at which the popup opens.
 *
 * @param below - The distance from the top of the window to the bottom of the selection or of
 *   the highlight.
 * @param anchorTop - The distance from the top of the window to the top of the selection or of
 *   the highlight.
 * @param height - The height of the popup, in pixels.
 * @param viewportHeight - The height of the window, in pixels.
 * @returns The distance from the top of the window. The popup is under the selection when it
 *   has room, above it otherwise, and never above the top of the window.
 */
export function popupTop(
  below: number,
  anchorTop: number,
  height: number,
  viewportHeight: number
): number {
  if (below + height <= viewportHeight - POPUP_MARGIN) {
    return below;
  }
  return Math.max(POPUP_MARGIN, anchorTop - height);
}
