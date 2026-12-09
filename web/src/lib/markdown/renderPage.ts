/**
 * The Markdown of the page of an item, from its blocks.
 *
 * `renderBlocks` is the port of `render_blocks` of `crates/nazarick-core/src/blocks/render.rs`:
 * it joins the blocks with the gap before each block. `renderGroups` cuts the page in the
 * units of the rendered view, and `pageTextWithMarks` marks the phantom blocks.
 * `renderSegments` cuts a list of blocks at its Mermaid blocks: the views of the whole page
 * show each Mermaid block as a diagram between the segments of text.
 */

import type { BlockView, Gap } from '../api/schemas.js';
import {mermaidSource} from '../mermaid/detect.js';

/** The text before a block, from its gap. */
export function blockSeparator(gap: Gap): string {
  switch (gap) {
    case 'newline':
      return '\n';
    case 'blank':
      return '\n\n';
    case 'quote':
      return '\n>\n';
  }
}

/** The markup of a block without the line breaks at its end. */
function trimBlock(markdown: string): string {
  return markdown.replace(/\n+$/, '');
}

/**
 * Joins the blocks to the Markdown of the page.
 *
 * Before each block after the first, the gap of the block gives the text between the blocks:
 * one line break for `newline`, an empty line for `blank`, and a line with the blockquote
 * marker for `quote`. The line breaks at the end of the markup of a block are removed, so the
 * result ends with exactly one line break. No block gives the empty string.
 *
 * @param blocks - The blocks of the page, in the order of the positions.
 * @returns The Markdown of the page.
 */
export function renderBlocks(blocks: BlockView[]): string {
  let text = '';
  blocks.forEach((block, index) => {
    if (index > 0) {
      text += blockSeparator(block.gap_before);
    }
    text += trimBlock(block.markdown);
  });
  return text === '' ? '' : `${text}\n`;
}

/**
 * The line of the gate after a phantom block, or an empty string when the block is not
 * phantom or has no gate.
 */
function gateMark(block: BlockView): string {
  return block.phantom && block.gate !== null ? `\n<!-- gate: ${block.gate} -->` : '';
}

/** A block with the line of its gate at the end of its markup, when the block is phantom. */
function withGateMark(block: BlockView): BlockView {
  return gateMark(block) === '' ? block : {...block, markdown: `${trimBlock(block.markdown)}${gateMark(block)}`};
}

/** The number of line breaks of a text. A text with no line break is on one line. */
export function countLineBreaks(text: string): number {
  let count = 0;
  for (let index = 0; index < text.length; index++) {
    if (text[index] === '\n') {
      count += 1;
    }
  }
  return count;
}

/**
 * The Markdown of one block in a view of the whole page, with its separator.
 *
 * The views of the whole page show many blocks as one text. A piece lets each block keep
 * its own element (the root of the comments) inside that text.
 */
export interface Piece {
  /** The id of the block. */
  id: string;
  /** The separator before the block: an empty string for the first block of the list. */
  gap: string;
  /** The markup of the block without its line breaks at the end, with the line of its gate when `withMarks` is `true`. */
  markdown: string;
}

/**
 * The pieces of a list of blocks. The join of `gap` and `markdown` over the pieces is the
 * Markdown of the list without its last line break (`renderBlocks` or `pageTextWithMarks`).
 *
 * @param blocks - The blocks, in the order of the positions.
 * @param withMarks - `true` to add the line of the gate after each phantom block.
 * @returns One piece for each block.
 */
export function renderPieces(blocks: BlockView[], withMarks: boolean): Piece[] {
  return blocks.map((block, index) => ({
    id: block.id,
    gap: index === 0 ? '' : blockSeparator(block.gap_before),
    markdown: `${trimBlock(block.markdown)}${withMarks ? gateMark(block) : ''}`
  }));
}

/**
 * The blocks of a list that have an id of `ids`, in the order of the list.
 *
 * @param blocks - The blocks, in the order of the positions.
 * @param ids - The ids of the blocks to keep.
 * @returns The blocks that have an id of the list.
 */
export function blocksOfIds(blocks: BlockView[], ids: readonly string[]): BlockView[] {
  const wanted = new Set(ids);
  return blocks.filter((block) => wanted.has(block.id));
}

/** The lines of a block in the Markdown of a page: from `first` to `last`, the first line is 0. */
export interface LineRange {
  /** The id of the block. */
  id: string;
  /** The line of the first line of the block. */
  first: number;
  /** The line of the last line of the block. */
  last: number;
}

/**
 * The lines of each piece in the Markdown of the pieces. A piece is on one line for each of
 * its line breaks, and one line more. The lines of the block start after the line breaks of
 * its separator. The rendered view uses the lines to find the blocks of a token of `marked`
 * (`web/src/lib/markdown/blockLines.ts`).
 *
 * @param pieces - The pieces of a view, with no mark of a gate.
 * @returns The lines of each block, in the order of the pieces.
 */
export function lineRanges(pieces: Piece[]): LineRange[] {
  let cursor = 0;
  return pieces.map((piece) => {
    const first = cursor + countLineBreaks(piece.gap);
    const last = first + countLineBreaks(piece.markdown);
    cursor += countLineBreaks(piece.gap) + countLineBreaks(piece.markdown);
    return {id: piece.id, first, last};
  });
}

/** A maximal run of consecutive blocks with the same `phantom` flag; the rendered view shows it as one element. */
export interface Group {
  /** The Markdown of the group: `renderBlocks` of its blocks. */
  markdown: string;
  /** The ids of the blocks of the group. */
  blockIds: string[];
  /** `true` when one of the blocks of the group is phantom. */
  phantom: boolean;
  /** The labels of the gates of the phantom blocks of the group, without duplicates. */
  gates: string[];
  /** The segments of the group, by `renderSegments` with no mark of a gate. */
  segments: Segment[];
}

/**
 * One part of a list of blocks after the cut of `renderSegments`.
 *
 * A segment `text` is a run of the blocks that are not Mermaid blocks. A segment `diagram`
 * is one Mermaid block.
 *
 * Every segment has the separator that comes before its first block (the gap of that
 * block): an empty string for the first block of the list. The views do not show `gap`:
 * their style makes the space between the parts.
 */
export type Segment =
  | {
      type: 'text';
      /** The Markdown of the blocks of the segment, with no separator at its start and no line break at its end. */
      markdown: string;
      /** The ids of the blocks of the segment. */
      blockIds: string[];
      /** The separator before the first block of the segment. */
      gap: string;
    }
  | {
      type: 'diagram';
      /** The id of the block. */
      blockId: string;
      /** The Mermaid text of the diagram, without the fences. */
      source: string;
      /** The Markdown of the block, with no separator at its start and no line break at its end. */
      markdown: string;
      /** The separator before the block. */
      gap: string;
      /** `true` when the block is phantom. */
      phantom: boolean;
      /** The label of the gate of the block, or `null`. */
      gate: string | null;
    };

/** Makes the segment `text` of a run of blocks that are not Mermaid blocks. `gap` is the separator before the run. */
function makeTextSegment(blocks: BlockView[], gap: string): Extract<Segment, {type: 'text'}> {
  const pieces = renderPieces(blocks, false);
  const text = pieces.map((piece) => `${piece.gap}${piece.markdown}`).join('');
  return {type: 'text', markdown: text, blockIds: blocks.map((block) => block.id), gap};
}

/**
 * Cuts a list of blocks at its Mermaid blocks.
 *
 * A Mermaid block (`isMermaidBlock` of `web/src/lib/mermaid/detect.ts`) is one segment
 * `diagram`. A maximal run of the other blocks is one segment `text`. With `withMarks`,
 * the Markdown of a phantom block ends with the line `<!-- gate: <label> -->`, as in
 * `pageTextWithMarks`.
 *
 * The gap of the first block of the list is not used, as in `renderBlocks`. The
 * concatenation of `gap` and `markdown` over the segments is `renderBlocks(blocks)` (or
 * `pageTextWithMarks(blocks)`) without its last line break.
 *
 * @param blocks - The blocks, in the order of the positions.
 * @param withMarks - `true` to add the line of the gate after each phantom block.
 * @returns The segments, in the order of the blocks. No block gives no segment.
 */
export function renderSegments(blocks: BlockView[], withMarks: boolean): Segment[] {
  const segments: Segment[] = [];
  let run: BlockView[] = [];
  let runGap = '';
  const textSegment = (): void => {
    if (run.length > 0) {
      segments.push(makeTextSegment(run, runGap));
      run = [];
    }
  };
  const marked = withMarks ? blocks.map(withGateMark) : blocks;
  marked.forEach((block, index) => {
    const gap = index === 0 ? '' : blockSeparator(block.gap_before);
    // The detection reads the block without the line of the gate.
    const source = mermaidSource(blocks[index]!);
    if (source === null) {
      if (run.length === 0) {
        runGap = gap;
      }
      run.push(block);
      return;
    }
    textSegment();
    segments.push({
      type: 'diagram',
      blockId: block.id,
      source,
      markdown: trimBlock(block.markdown),
      gap,
      phantom: block.phantom,
      gate: block.gate
    });
  });
  textSegment();
  return segments;
}

/** Makes the group of a run of blocks that follow each other. */
function makeGroup(blocks: BlockView[]): Group {
  const phantomBlocks = blocks.filter((block) => block.phantom);
  const gates = phantomBlocks
    .map((block) => block.gate)
    .filter((gate): gate is string => gate !== null);
  return {
    markdown: renderBlocks(blocks),
    blockIds: blocks.map((block) => block.id),
    phantom: phantomBlocks.length > 0,
    gates: [...new Set(gates)],
    segments: renderSegments(blocks, false)
  };
}

/**
 * Cuts the page in the groups of the rendered view.
 *
 * A group is a maximal run of consecutive blocks that have the same `phantom` flag: a page
 * with no phantom block is one group. The reason of the groups is the mark of a phantom
 * block: it needs an element around the blocks that it marks. A run of blocks renders as
 * one Markdown text (`renderBlocks`), so a list, a table, or a blockquote stays whole
 * inside a run.
 *
 * @param blocks - The blocks of the page, in the order of the positions.
 * @returns The groups, in the order of the page.
 */
export function renderGroups(blocks: BlockView[]): Group[] {
  const groups: Group[] = [];
  let run: BlockView[] = [];
  blocks.forEach((block) => {
    if (run.length > 0 && run[0]!.phantom !== block.phantom) {
      groups.push(makeGroup(run));
      run = [];
    }
    run.push(block);
  });
  if (run.length > 0) {
    groups.push(makeGroup(run));
  }
  return groups;
}

/**
 * The Markdown of the page with a mark after each phantom block.
 *
 * The mark is the line `<!-- gate: <label> -->`, on its own line after the block and before
 * the separator of the next block. The text view of the whole page shows it.
 *
 * @param blocks - The blocks of the page, in the order of the positions.
 * @returns The Markdown of the page with the marks.
 */
export function pageTextWithMarks(blocks: BlockView[]): string {
  return renderBlocks(blocks.map(withGateMark));
}
