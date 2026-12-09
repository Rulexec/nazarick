/**
 * The conversion of the Markdown of a page to HTML, with `marked`.
 *
 * The output goes to the DOM with `{@html}` in a component, thus three security rules hold
 * here, each one with a test in `renderMarkdown.test.ts`:
 *
 * 1. The raw HTML of the page is escaped. `marked` gives the HTML of a page as it is, so the
 *    renderer of the tokens `html` writes the text of the tag in place of the tag.
 * 2. A link whose target has a scheme other than `http`, `https` and `mailto` (for example
 *    `javascript:`) is text, not a link. The renderer of the tokens `link` writes the text
 *    of the link only. A target with no scheme (a relative path, or a `#anchor`) is accepted.
 * 3. An image whose source has a scheme other than `http` and `https` (for example `data:`),
 *    or no scheme (a relative path), is not an image: the renderer of the tokens `image`
 *    writes the alternative text only. A page shows an image of the web only.
 *
 * The mechanism is a `RendererObject`: an object with the three functions that replace the
 * functions of the default renderer. `marked` copies the own keys of that object onto its
 * renderer, thus a class with methods on its prototype has no effect here.
 */

import { Marked } from 'marked';
import type { Renderer, RendererObject, Tokens } from 'marked';

/** The schemes that a link of a page can have. */
const SAFE_SCHEMES: ReadonlySet<string> = new Set(['http', 'https', 'mailto']);

/** The schemes that the source of an image can have. A source with no scheme is refused. */
const SAFE_IMAGE_SCHEMES: ReadonlySet<string> = new Set(['http', 'https']);

/** The form of a scheme at the start of a target, for example `https:`. */
const SCHEME = /^([a-zA-Z][a-zA-Z0-9+.-]*):/;

/**
 * Escapes the five characters of HTML, so the browser shows the text and reads no tag.
 */
export function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

/**
 * The target without the characters that a browser ignores in a URL (the spaces, the tab,
 * the line break) and with its numeric entities decoded, for the check of the scheme.
 */
function normalizeHref(href: string): string {
  return href
    .replace(/[\u0000-\u0020]/g, '')
    .replace(/&#x([0-9a-f]+);/gi, (_match, code: string) => String.fromCodePoint(parseInt(code, 16)))
    .replace(/&#(\d+);/g, (_match, code: string) => String.fromCodePoint(parseInt(code, 10)));
}

/**
 * `true` when a target has no scheme, or one of the schemes of `schemes`.
 *
 * @param target - The target of a link or the source of an image.
 * @param schemes - The schemes that the target can have.
 * @param allowNoScheme - `true` when a target with no scheme is accepted (a relative path).
 */
function hasSafeScheme(
  target: string,
  schemes: ReadonlySet<string>,
  allowNoScheme: boolean
): boolean {
  const match = SCHEME.exec(normalizeHref(target));
  if (match === null) {
    return allowNoScheme;
  }
  return schemes.has(match[1]!.toLowerCase());
}

/**
 * `true` when a link can have the target `href`: no scheme, or one of `http`, `https` and
 * `mailto`.
 */
export function isSafeHref(href: string): boolean {
  return hasSafeScheme(href, SAFE_SCHEMES, true);
}

/**
 * `true` when an image can have the source `src`: the scheme is `http` or `https`. A source
 * with no scheme (a relative path) and a source with another scheme are refused.
 */
export function isSafeImageSrc(src: string): boolean {
  return hasSafeScheme(src, SAFE_IMAGE_SCHEMES, false);
}

/** Rule 1: the raw HTML is text. */
export function renderHtml({ text }: Tokens.HTML | Tokens.Tag): string {
  return escapeHtml(text);
}

/** Rule 2: a link with an unsafe target is its text. */
function renderLink(this: Renderer, { href, title, tokens }: Tokens.Link): string {
  const text = this.parser.parseInline(tokens);
  if (!isSafeHref(href)) {
    return text;
  }
  // The rule of `marked`: a target that `encodeURI` refuses gives the text only.
  let cleanHref: string;
  try {
    cleanHref = encodeURI(href).replace(/%25/g, '%');
  } catch {
    return text;
  }
  let out = `<a href="${escapeHtml(cleanHref)}"`;
  if (title) {
    out += ` title="${escapeHtml(title)}"`;
  }
  return `${out}>${text}</a>`;
}

/** Rule 3: an image with an unsafe source is its alternative text. */
function renderImage(this: Renderer, { href, title, text, tokens }: Tokens.Image): string {
  // The rule of `marked`: the alternative text of an image with tokens is its inline content.
  const alt = tokens ? this.parser.parseInline(tokens, this.parser.textRenderer) : text;
  if (!isSafeImageSrc(href)) {
    return escapeHtml(alt);
  }
  let cleanHref: string;
  try {
    cleanHref = encodeURI(href).replace(/%25/g, '%');
  } catch {
    return escapeHtml(alt);
  }
  let out = `<img src="${escapeHtml(cleanHref)}" alt="${escapeHtml(alt)}"`;
  if (title) {
    out += ` title="${escapeHtml(title)}"`;
  }
  return `${out}>`;
}

/**
 * The renderer of the pages of Nazarick: the three security rules. The functions of the
 * blocks with the ids of the blocks use it too (`web/src/lib/markdown/renderMarkdownBlocks.ts`).
 */
export const pageRenderer: RendererObject = {
  html: renderHtml,
  link: renderLink,
  image: renderImage
};

/** The instance of `marked` of the pages: GFM (tables, task lists), the three rules, no async. */
const marked = new Marked({
  gfm: true,
  breaks: false,
  async: false,
  renderer: pageRenderer
});

/**
 * Converts the Markdown of a page to HTML.
 *
 * The output has no tag of the raw HTML of the page, no link with a scheme other than
 * `http`, `https` and `mailto`, and no image with a source other than `http` and `https`.
 * The tables and the task lists of GFM are on.
 *
 * @param text - The Markdown of a page, or of a group of blocks.
 * @returns The HTML.
 */
export function renderMarkdown(text: string): string {
  return marked.parse(text, { async: false });
}
