import type {Action} from 'svelte/action';

/** What a tooltip shows: the text of the element, and an optional hint. */
export interface TooltipParams {
  /** The full text of the element. */
  text: string;
  /** How the element is what it is, or `null`. */
  hint: string | null;
}

/**
 * Sets the tooltip of an element that cuts its text with an ellipsis.
 *
 * When the text does not fit in the element, the tooltip has the full text, and the hint
 * below it. When the text fits, the tooltip has the hint only, or no tooltip when there is
 * no hint. The action reads the size of the element when it mounts, when its parameters
 * change, and when a `ResizeObserver` tells that its box changed.
 */
export const tooltipIfOverflow: Action<HTMLElement, TooltipParams> = (node, params) => {
  let current = params;
  const apply = (): void => applyTooltip(node, current);
  const observer = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(apply);
  observer?.observe(node);
  apply();

  return {
    update(next: TooltipParams): void {
      current = next;
      apply();
    },
    destroy(): void {
      observer?.disconnect();
    }
  };
};

/** Puts the tooltip on the element, or takes it off. */
function applyTooltip(node: HTMLElement, params: TooltipParams): void {
  const overflowed = node.scrollWidth > node.clientWidth;
  const tooltip = overflowed
    ? params.hint === null
      ? params.text
      : `${params.text}\n${params.hint}`
    : params.hint;
  if (tooltip === null) {
    node.removeAttribute('title');
  } else {
    node.setAttribute('title', tooltip);
  }
}
