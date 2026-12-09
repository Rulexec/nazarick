/**
 * The helpers of the tests of the components.
 *
 * A test builds a real root store on the false API (`createTestApp`), gives the store to the
 * component through the context option of `render`, and waits for the load of the store
 * (`waitFor`) and for the update of the DOM (`settle`).
 */

import {cleanup} from '@testing-library/svelte';
import {APP_STORE_KEY} from '../../context.js';
import {createFalseApi, flush, setBrowserUrl, waitFor, type FalseApi} from '../../stores/testHelpers.js';
import {AppStore} from '../../stores/AppStore.js';

/**
 * Makes the root store of a test on the false API.
 *
 * The URL must be set before: the router reads the location when the store registers its
 * routes. The store starts like the application (`start`): the router listens to the
 * browser, and the description loads.
 *
 * @param url - The URL of the page of the test.
 * @param api - The false API, when the test sets its answers before.
 * @returns The store and its API.
 */
export function startTestApp(url: string, api: FalseApi = createFalseApi()): {app: AppStore; api: FalseApi} {
  setBrowserUrl(url);
  const app = new AppStore({api});
  app.start();
  return {app, api};
}

/** The context of Svelte that gives the root store to a component. */
export function appContext(app: AppStore): Map<unknown, unknown> {
  return new Map<unknown, unknown>([[APP_STORE_KEY, app]]);
}

/**
 * Waits for a condition of a store (the end of a load), then for the update of the DOM.
 *
 * @param predicate - The condition of the end of the load.
 */
export async function settle(predicate: () => boolean): Promise<void> {
  await waitFor(predicate);
  await flush();
}

/**
 * Clicks on an element with the values of the test, and gives the event. A test reads
 * `defaultPrevented` on it: `false` means that the browser does its normal work (a new tab,
 * or a load of the page).
 *
 * `fireEvent.click` of the library is asynchronous and gives no event.
 *
 * @param target - The element to click on.
 * @param init - The values of the click: `metaKey`, `ctrlKey`, `button`, ...
 * @returns The event, after its dispatch.
 */
export function clickEvent(target: Element, init: MouseEventInit = {}): MouseEvent {
  const event = new MouseEvent('click', {bubbles: true, cancelable: true, button: 0, ...init});
  target.dispatchEvent(event);
  return event;
}

/** Ends a test: the components go, then the store drops its reactions and its listeners. */
export function endTestApp(app: AppStore): void {
  cleanup();
  app.dispose();
}

/**
 * Makes a range on the text nodes of an element, from the offset `start` to the offset
 * `end` in the text of the element.
 *
 * @param element - The element that has the text.
 * @param start - The offset of the start, in the join of the text nodes.
 * @param end - The offset of the end.
 * @returns The range.
 */
export function textRange(element: Element, start: number, end: number): Range {
  const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
  let offset = 0;
  let startNode: Node = element;
  let startOffset = 0;
  let endNode: Node = element;
  let endOffset = 0;
  for (let node = walker.nextNode(); node !== null; node = walker.nextNode()) {
    const nodeEnd = offset + (node as Text).length;
    if (startNode === element && start <= nodeEnd) {
      startNode = node;
      startOffset = start - offset;
    }
    if (end <= nodeEnd) {
      endNode = node;
      endOffset = end - offset;
      break;
    }
    offset = nodeEnd;
  }
  const range = document.createRange();
  range.setStart(startNode, startOffset);
  range.setEnd(endNode, endOffset);
  return range;
}

/**
 * Makes the selection of the browser: the range `start` to `end` in the text of an element.
 *
 * @param element - The element that has the text.
 * @param start - The offset of the start, in the join of the text nodes.
 * @param end - The offset of the end.
 */
export function selectText(element: Element, start: number, end: number): void {
  const selection = window.getSelection();
  if (selection === null) {
    return;
  }
  selection.removeAllRanges();
  selection.addRange(textRange(element, start, end));
}
