/**
 * The conversion of the Markdown of a page to HTML, with the ids of the blocks on the
 * elements of the blocks.
 *
 * The rendered view of the whole page gives the HTML of many blocks as one text, and a
 * comment needs the block of a selection. Thus each element of a block has the attribute
 * `data-block-ids`: `<p>`, `<h1>` to `<h6>`, `<pre>`, a `<span>` for a block of HTML, `<li>`
 * and `<tr>`. The selection finds its block with `closest('[data-block-ids]')`.
 *
 * The mechanism: `annotateBlockIds` (`blockLines.ts`) writes the blocks of each token on the
 * token, then one parse writes the attribute. Each function of a block calls the function of
 * the default renderer of `marked` and adds the attribute to the first tag: the output is the
 * HTML of `renderMarkdown` plus the attributes. The three rules of security of
 * `renderMarkdown.ts` hold: the instance has the same renderer for the other functions.
 */

import {Marked, Renderer, type Token, type Tokens} from 'marked';
import {annotateBlockIds, type BlockToken} from './blockLines.js';
import {escapeHtml, pageRenderer, renderHtml} from './renderMarkdown.js';
import type {Piece} from './renderPage.js';

/** A token with the annotation of `annotateBlockIds`. */
type Annotated<T> = T & {
  blockIds?: string[];
  rowBlockIds?: string[][];
};

/**
 * The attribute `data-block-ids` of a list of ids, with a space at its start. An empty list
 * gives an empty text.
 */
function idsAttribute(ids: readonly string[] | undefined): string {
  if (ids === undefined || ids.length === 0) {
    return '';
  }
  return ` data-block-ids="${ids.map(escapeHtml).join(' ')}"`;
}

/**
 * Adds the attribute to the first tag `tag` of an HTML. The tag is `<p>`, `<h2>`, `<pre>` or
 * `<li>`: the attribute goes before the `>`.
 */
function withIds(html: string, tag: string, ids: readonly string[] | undefined): string {
  const attribute = idsAttribute(ids);
  return attribute === '' ? html : html.replace(tag, `${tag.slice(0, -1)}${attribute}>`);
}

/** A paragraph: the default HTML with the attribute on the `<p>`. */
function paragraph(this: Renderer, token: Annotated<Tokens.Paragraph>): string {
  return withIds(Renderer.prototype.paragraph.call(this, token), '<p>', token.blockIds);
}

/** A heading: the default HTML with the attribute on the `<h<depth>>`. */
function heading(this: Renderer, token: Annotated<Tokens.Heading>): string {
  const html = Renderer.prototype.heading.call(this, token);
  return withIds(html, `<h${token.depth}>`, token.blockIds);
}

/** A code block: the default HTML with the attribute on the `<pre>`. */
function code(this: Renderer, token: Annotated<Tokens.Code>): string {
  return withIds(Renderer.prototype.code.call(this, token), '<pre>', token.blockIds);
}

/** A block of HTML: the text of the block (rule 1: the raw HTML is text) in a `<span>` with the attribute. */
function html(this: Renderer, token: Annotated<Tokens.HTML | Tokens.Tag>): string {
  const text = renderHtml(token);
  const attribute = idsAttribute(token.blockIds);
  if (attribute === '' || !text.endsWith('\n')) {
    return attribute === '' ? text : `<span${attribute}>${text}</span>`;
  }
  // The line breaks at the end of the block stay outside the span.
  const body = text.replace(/\n+$/, '');
  return `<span${attribute}>${body}</span>${text.slice(body.length)}`;
}

/** An item of a list (the token `list_item`): the default HTML with the attribute on the `<li>`. */
function listitem(this: Renderer, item: Annotated<Tokens.ListItem>): string {
  return withIds(Renderer.prototype.listitem.call(this, item), '<li>', item.blockIds);
}

/**
 * A table: the HTML of the default function (the header in `<thead>`, the body in
 * `<tbody>`, each cell with `tablecell`), with the attribute on each `<tr>`. A `<tr>` can
 * have no `<span>` in it: the attribute is on the row.
 */
function table(this: Renderer, token: Annotated<Tokens.Table>): string {
  const rows = token.rowBlockIds ?? [];
  const row = (cells: Tokens.TableCell[], ids: string[] | undefined): string =>
    `<tr${idsAttribute(ids)}>\n${cells.map((cell) => this.tablecell(cell)).join('')}</tr>\n`;
  const header = row(token.header, rows[0]);
  const body = token.rows.map((cells, index) => row(cells, rows[index + 1])).join('');
  return `<table>\n<thead>\n${header}</thead>\n${body === '' ? '' : `<tbody>${body}</tbody>`}</table>\n`;
}

/** The renderer of the pages with the ids of the blocks: the three rules, and the six functions of the blocks. */
const blockRenderer = {
  ...pageRenderer,
  paragraph,
  heading,
  code,
  html,
  listitem,
  table
};

/** The instance of `marked` of the rendered view with the ids: the options of `renderMarkdown.ts`. */
const blockMarked = new Marked({
  gfm: true,
  breaks: false,
  async: false,
  renderer: blockRenderer
});

/**
 * Reads the Markdown in tokens of the blocks. A test uses it to read the annotation.
 *
 * @param text - The Markdown of a page, or of a group of blocks.
 * @returns The tokens of the top level.
 */
export function lexMarkdown(text: string): BlockToken[] {
  return blockMarked.lexer(text) as BlockToken[];
}

/**
 * Converts the Markdown of a group of blocks to HTML, with the ids of the blocks on the
 * elements of the blocks.
 *
 * @param markdown - The Markdown of the group (`Group.markdown`).
 * @param pieces - The pieces of the blocks of the group, with no mark of a gate.
 * @returns The HTML of `renderMarkdown` plus the attributes `data-block-ids`.
 */
export function renderMarkdownWithBlocks(markdown: string, pieces: Piece[]): string {
  const tokens = lexMarkdown(markdown);
  annotateBlockIds(tokens, pieces);
  return blockMarked.parser(tokens as unknown as Token[]) as string;
}
