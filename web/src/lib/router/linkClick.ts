/**
 * The rules of the click on a link.
 *
 * A link of the application is an `<a href>`: the browser knows its address, thus Cmd+Click,
 * the middle button and the menu of the right button open it in a new tab. A plain click does
 * not need the browser: the router changes the page with no reload (see `Router.start`).
 *
 * The anchor can be an anchor of HTML or an anchor of SVG (a node of the page `/graph`). The
 * functions read the attribute `href`, which the two have. The page has no element `<base>`,
 * thus the address resolved against the location of the page is the address of the anchor.
 *
 * These functions are pure: they read the event and the anchor, and they change nothing. The
 * router calls them from its listener.
 */

import type {RouterLocation} from './types.js';

/** `true` when one of the modifier keys is down: the browser opens a new tab, a new window, or a download. */
function hasModifierKey(event: MouseEvent): boolean {
  return event.metaKey || event.ctrlKey || event.shiftKey || event.altKey;
}

/** The anchor of the link that the click is on, or `null` when the click is not a plain click on a link. */
export function linkAnchorOf(event: MouseEvent): Element | null {
  if (event.defaultPrevented || event.button !== 0 || hasModifierKey(event)) {
    return null;
  }
  const target = event.target;
  if (!(target instanceof Element)) {
    return null;
  }
  const anchor = target.closest<Element>('a[href]');
  if (anchor === null) {
    return null;
  }
  // `target` and `download` are the two commands that the anchor gives to the browser.
  if (anchor.hasAttribute('target') || anchor.hasAttribute('download')) {
    return null;
  }
  return anchor;
}

/**
 * The location of the link of a plain click, or `null` when the browser must do its normal
 * work: the click is not on a link, or a modifier key is down, or the link is of another
 * origin, or a handler prevented the event before.
 *
 * @param event - The click.
 * @returns The location of the `href` of the link, without the origin.
 */
export function locationOfLinkClick(event: MouseEvent): RouterLocation | null {
  const anchor = linkAnchorOf(event);
  if (anchor === null) {
    return null;
  }
  // The address resolves against the page: a relative address and a hash give their absolute
  // form. The attribute is read, not the property `href`: an anchor of SVG has no such
  // property in the form of a text.
  let url: URL;
  try {
    url = new URL(anchor.getAttribute('href') ?? '', window.location.href);
  } catch {
    return null;
  }
  if (url.origin !== window.location.origin) {
    return null;
  }
  return {path: url.pathname, search: new URLSearchParams(url.search), hash: url.hash};
}

/**
 * `true` when the click is a plain click on a link that replaces the entry in the history of
 * the browser: the anchor has the attribute `data-router="replace"`.
 *
 * @param event - The click.
 */
export function isReplaceLink(event: MouseEvent): boolean {
  return linkAnchorOf(event)?.getAttribute('data-router') === 'replace';
}
