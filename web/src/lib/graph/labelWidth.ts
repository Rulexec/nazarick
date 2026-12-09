/**
 * The width of the text of a label, measured with the font of the browser.
 *
 * The labels of the page `/graph` take the font of the body (`global.css`) at 12 pixels. The
 * font is a stack of system fonts: it changes with the browser and with the system. A canvas
 * gives the width of a text with that font before the page draws the label, and the layout
 * keeps two labels apart by that width (`layout.ts`). The estimate of `model.ts`
 * (`labelWidthOf`) stands in where no canvas is: in jsdom, for the tests.
 */

import {LABEL_FONT_SIZE} from './model.js';

/** The font of a canvas when the font of the body is not readable. */
const FALLBACK_FONT = 'sans-serif';

/**
 * Reads the font of the labels on the body of the page and makes a function that measures a
 * label. The function gives `null` when the document, a canvas, or the style of the body is
 * not there.
 */
export function labelMeasurer(): ((label: string) => number) | null {
  if (typeof document === 'undefined') {
    return null;
  }
  const context = document.createElement('canvas').getContext('2d');
  if (context === null) {
    return null;
  }
  const family = document.body === null ? FALLBACK_FONT : getComputedStyle(document.body).fontFamily || FALLBACK_FONT;
  context.font = `${LABEL_FONT_SIZE}px ${family}`;
  // A text of a font that the browser refuses leaves the font of the canvas as it was: the
  // measure would be with the wrong font.
  if (!context.font.startsWith(`${LABEL_FONT_SIZE}px`)) {
    context.font = `${LABEL_FONT_SIZE}px ${FALLBACK_FONT}`;
  }
  return (label: string): number => context.measureText(label).width;
}
