import {describe, it, expect, beforeEach, afterEach, vi} from 'vitest';
import {ItemStore} from './ItemStore.js';
import {AppStore} from './AppStore.js';
import {ApiError} from '../lib/api/nazarickApi.js';
import {
  browserNavigatesTo,
  createFalseApi,
  deferred,
  flush,
  makeBlock,
  makeDescribe,
  makeItem,
  makeRow,
  setBrowserUrl,
  waitFor
} from './testHelpers.js';
import type {DescribeOutput, ItemFull, ItemRow, RelationView} from '../lib/api/schemas.js';

describe('ItemStore', () => {
  let api: ReturnType<typeof createFalseApi>;
  let app: AppStore;

  beforeEach(() => {
    setBrowserUrl('/');
    localStorage.clear();
    api = createFalseApi();
    app = new AppStore({api});
    // The router listens to the browser: the tests simulate the button Back.
    app.router.start();
  });

  afterEach(() => {
    app.dispose();
    vi.restoreAllMocks();
  });

  it('starts empty', () => {
    const store = new ItemStore({app, api});

    expect(store.item).toBeNull();
    expect(store.loading).toBe(false);
    expect(store.error).toBeNull();
    expect(store.view).toBe('blocks');
    expect(store.render).toBe('text');
    expect(store.renderEnabled).toBe(false);
    expect(store.anchor).toBeNull();
    expect(store.version).toBeNull();
    expect(store.isOldVersion).toBe(false);
    expect(store.blocks).toEqual([]);
    expect(store.pageText).toBe('');
    expect(store.pageGroups).toEqual([]);
    expect(store.diagrams).toBe('source');
    expect(store.hasDiagrams).toBe(false);
    expect(store.mermaidSources.size).toBe(0);
    expect(store.pageSegments).toEqual([]);
  });

  describe('the load', () => {
    it('loads the item when the route gets the data of an item', async () => {
      api.item.mockResolvedValue(makeItem());
      const store = app.item;

      app.itemRoute.open('7');
      await waitFor(() => !store.loading);

      expect(api.item).toHaveBeenCalledTimes(1);
      expect(api.item).toHaveBeenCalledWith('7', false);
      expect(store.item?.id).toBe(7);
      expect(store.error).toBeNull();
      expect(store.loading).toBe(false);
      expect(store.version).toBe(3);
      expect(store.latestVersion).toBe(3);
    });

    it('loads the old version when the data has a version', async () => {
      api.itemVersion.mockResolvedValue(makeItem({version: 2, title: 'Old'}));
      const store = app.item;

      app.itemRoute.open('7', {version: 2});
      await waitFor(() => !store.loading);

      expect(api.itemVersion).toHaveBeenCalledWith('7', 2);
      expect(api.item).not.toHaveBeenCalled();
      expect(store.item?.title).toBe('Old');
      expect(store.version).toBe(2);
      expect(store.isOldVersion).toBe(true);
      expect(store.latestVersion).toBeNull();
    });

    it('keeps the version of the current item when the page shows an old version of it', async () => {
      api.item.mockResolvedValue(makeItem({version: 3}));
      api.itemVersion.mockResolvedValue(makeItem({version: 2}));
      const store = app.item;

      app.itemRoute.open('7');
      await waitFor(() => store.item !== null);
      app.itemRoute.openVersion(2);
      await waitFor(() => store.item?.version === 2);

      expect(store.version).toBe(2);
      expect(store.latestVersion).toBe(3);
    });

    it('clears the item when the data is null', async () => {
      api.item.mockResolvedValue(makeItem());
      const store = app.item;
      app.itemRoute.open('7');
      await waitFor(() => store.item !== null);

      browserNavigatesTo('/');

      expect(store.item).toBeNull();
      expect(store.loading).toBe(false);
      expect(store.version).toBeNull();
    });

    it('does not load again when only a toggle or the hash changes', async () => {
      api.item.mockResolvedValue(makeItem());
      const store = app.item;
      app.itemRoute.open('7');
      await waitFor(() => store.item !== null);

      store.setView('page');
      store.setRender('html');
      store.setDiagrams('rendered');
      browserNavigatesTo('/items/7?view=page&render=html&diagrams=rendered#block-1');

      await flush();

      expect(api.item).toHaveBeenCalledTimes(1);
      expect(store.anchor).toBe('block-1');
      expect(store.view).toBe('page');
      expect(store.render).toBe('html');
      expect(store.diagrams).toBe('rendered');
    });

    it('keeps the message of an ApiError, with the ApiError', async () => {
      api.item.mockRejectedValue(new ApiError('not_found', 'No item 9.', {field: 'id'}));
      const store = app.item;

      app.itemRoute.open('9');
      await waitFor(() => !store.loading);

      expect(store.item).toBeNull();
      expect(store.error).toBe('No item 9.');
      expect(store.apiError?.code).toBe('not_found');
      expect(store.apiError?.field).toBe('id');
    });

    it('keeps the message of a TypeError when the daemon is not reachable', async () => {
      api.item.mockRejectedValue(new TypeError('Failed to fetch'));
      const store = app.item;

      app.itemRoute.open('7');
      await waitFor(() => !store.loading);

      expect(store.error).toBe('Failed to fetch');
      expect(store.apiError).toBeNull();
    });
  });

  describe('the id in the URL', () => {
    it('after a load of a slug, the data of the route has the digits of the id, and the browser gets no entry', async () => {
      api.item.mockResolvedValue(makeItem({id: 8, slug: 'memory-index'}));
      setBrowserUrl('/items/memory-index');
      const pushState = vi.spyOn(window.history, 'pushState');
      const replaceState = vi.spyOn(window.history, 'replaceState');
      const other = new AppStore({api});
      // The read makes the store, and the store reads the data of the route.
      void other.item;

      await waitFor(() => other.itemRoute.data?.id === '8');

      expect(other.itemRoute.data).toEqual({id: '8', hash: '', replaceCounter: 1});
      expect(window.location.pathname).toBe('/items/8');
      expect(replaceState).toHaveBeenCalledTimes(1);
      expect(pushState).not.toHaveBeenCalled();
      // The store has the item: it does not load it again.
      await flush();
      expect(api.item).toHaveBeenCalledTimes(1);
      expect(api.item).toHaveBeenCalledWith('memory-index', false);
      other.dispose();
    });

    it('the URL does not change when the data has the digits of the id', async () => {
      api.item.mockResolvedValue(makeItem({id: 8}));
      const replaceState = vi.spyOn(window.history, 'replaceState');
      const store = app.item;

      app.itemRoute.open('8');
      await waitFor(() => store.item !== null);

      expect(app.itemRoute.data).toEqual({id: '8'});
      expect(replaceState).not.toHaveBeenCalled();
    });
  });

  describe('the races', () => {
    it('a slow load that is not the last does not replace the answer of the last load', async () => {
      const slow = deferred<ItemFull>();
      const fast = deferred<ItemFull>();
      api.item.mockImplementation((id) => (id === '7' ? slow.promise : fast.promise));
      const store = app.item;

      app.itemRoute.open('7');
      app.itemRoute.open('8');
      fast.resolve(makeItem({id: 8, title: 'Eight'}));
      await waitFor(() => !store.loading);

      expect(store.item?.id).toBe(8);
      expect(store.loading).toBe(false);

      slow.resolve(makeItem({id: 7, title: 'Seven'}));
      await flush();

      expect(store.item?.id).toBe(8);
      expect(store.item?.title).toBe('Eight');
      expect(store.loading).toBe(false);
    });

    it('the error of a slow load that is not the last does not show', async () => {
      const slow = deferred<ItemFull>();
      const fast = deferred<ItemFull>();
      api.item.mockImplementation((id) => (id === '7' ? slow.promise : fast.promise));
      const store = app.item;

      app.itemRoute.open('7');
      app.itemRoute.open('8');
      fast.resolve(makeItem({id: 8}));
      await waitFor(() => store.item !== null);

      slow.reject(new Error('late'));
      await flush();

      expect(store.error).toBeNull();
      expect(store.item?.id).toBe(8);
    });

    it('an answer that comes after the page closed does not reopen the item', async () => {
      const answer = deferred<ItemFull>();
      api.item.mockImplementation(() => answer.promise);
      const store = app.item;

      app.itemRoute.open('7');
      browserNavigatesTo('/');
      answer.resolve(makeItem());
      await flush();

      expect(store.item).toBeNull();
      expect(store.loading).toBe(false);
    });
  });

  describe('the two toggles', () => {
    it('view and render use the data of the route, then localStorage, then the defaults', async () => {
      api.item.mockResolvedValue(makeItem());
      const store = app.item;

      expect(store.view).toBe('blocks');
      expect(store.render).toBe('text');

      localStorage.setItem('nazarick.view', 'page');
      localStorage.setItem('nazarick.render', 'html');
      expect(store.view).toBe('page');
      expect(store.render).toBe('html');
      expect(store.renderEnabled).toBe(true);

      app.itemRoute.open('7', {hash: ''});
      await waitFor(() => store.item !== null);
      expect(store.view).toBe('page');

      app.itemRoute.setView('blocks');
      expect(store.view).toBe('blocks');
      expect(store.render).toBe('html');

      app.itemRoute.setRender('text');
      expect(store.render).toBe('text');
      expect(store.renderEnabled).toBe(false);
    });

    it('a value of the storage that is not known gives the default', () => {
      localStorage.setItem('nazarick.view', 'bogus');
      localStorage.setItem('nazarick.render', 'bogus');
      const store = app.item;

      expect(store.view).toBe('blocks');
      expect(store.render).toBe('text');
    });

    it('setView() and setRender() write the route and the storage, and replace the URL', async () => {
      api.item.mockResolvedValue(makeItem());
      const pushState = vi.spyOn(window.history, 'pushState');
      const replaceState = vi.spyOn(window.history, 'replaceState');
      const store = app.item;
      app.itemRoute.open('7');
      await waitFor(() => store.item !== null);

      store.setView('page');
      store.setRender('html');

      expect(app.itemRoute.data).toEqual({id: '7', view: 'page', render: 'html', replaceCounter: 2});
      expect(window.location.search).toBe('?view=page&render=html');
      expect(localStorage.getItem('nazarick.view')).toBe('page');
      expect(localStorage.getItem('nazarick.render')).toBe('html');
      expect(pushState).toHaveBeenCalledTimes(1);
      expect(replaceState).toHaveBeenCalledTimes(2);
    });

    it('the toggles write the storage when no page is open', () => {
      const store = app.item;

      store.setView('page');

      expect(localStorage.getItem('nazarick.view')).toBe('page');
      expect(app.itemRoute.data).toBeNull();
    });
  });

  describe('the toggle of the diagrams', () => {
    const FLOWCHART = 'flowchart LR\n    A --> B';
    const MERMAID = `\`\`\`mermaid\n${FLOWCHART}\n\`\`\`\n`;

    it('diagrams uses the data of the route, then localStorage, then the default', () => {
      const store = app.item;

      expect(store.diagrams).toBe('source');

      localStorage.setItem('nazarick.diagrams', 'rendered');
      expect(store.diagrams).toBe('rendered');

      app.itemRoute.open('7', {hash: ''});
      expect(store.diagrams).toBe('rendered');

      app.itemRoute.setDiagrams('source');
      expect(store.diagrams).toBe('source');
    });

    it('a value of the storage that is not known gives the default', () => {
      localStorage.setItem('nazarick.diagrams', 'svg');

      expect(app.item.diagrams).toBe('source');
    });

    it('setDiagrams() writes the route and the storage, and replaces the URL', async () => {
      api.item.mockResolvedValue(makeItem({blocks: [makeBlock({kind: 'code_block', markdown: MERMAID})]}));
      const pushState = vi.spyOn(window.history, 'pushState');
      const replaceState = vi.spyOn(window.history, 'replaceState');
      const store = app.item;
      app.itemRoute.open('7');
      await waitFor(() => store.item !== null);

      store.setDiagrams('rendered');

      expect(app.itemRoute.data).toEqual({id: '7', diagrams: 'rendered', replaceCounter: 1});
      expect(window.location.search).toBe('?diagrams=rendered');
      expect(localStorage.getItem('nazarick.diagrams')).toBe('rendered');
      expect(pushState).toHaveBeenCalledTimes(1);
      expect(replaceState).toHaveBeenCalledTimes(1);
      // The toggle does not load the item again.
      expect(api.item).toHaveBeenCalledTimes(1);
    });

    it('writes the storage when no page is open', () => {
      app.item.setDiagrams('rendered');

      expect(localStorage.getItem('nazarick.diagrams')).toBe('rendered');
      expect(app.itemRoute.data).toBeNull();
    });

    it('hasDiagrams is true only when a block is a Mermaid block', async () => {
      api.item.mockResolvedValue(
        makeItem({
          blocks: [
            makeBlock({id: 'text', markdown: 'The text.'}),
            makeBlock({id: 'code', position: 1, kind: 'code_block', markdown: '```rust\nfn main() {}\n```\n'})
          ]
        })
      );
      app.item.open('7');
      await waitFor(() => app.item.item !== null);

      expect(app.item.hasDiagrams).toBe(false);
      expect(app.item.mermaidSources.size).toBe(0);

      api.item.mockResolvedValue(
        makeItem({
          id: 8,
          blocks: [
            makeBlock({id: 'text', markdown: 'The text.'}),
            makeBlock({id: 'quote', position: 1, kind: 'quote', markdown: `> \`\`\`mermaid\n> ${FLOWCHART.split('\n').join('\n> ')}\n> \`\`\`\n`})
          ]
        })
      );
      app.item.open('8');
      await waitFor(() => app.item.item?.id === 8);

      // A diagram in a blockquote is a Mermaid block, without the marks of the quote.
      expect(app.item.hasDiagrams).toBe(true);
      expect([...app.item.mermaidSources]).toEqual([['quote', FLOWCHART]]);
    });

    it('pageSegments cuts the page at the Mermaid block, with the marks of the gates', async () => {
      api.item.mockResolvedValue(
        makeItem({
          blocks: [
            makeBlock({id: 'first', markdown: 'First.'}),
            makeBlock({id: 'ghost', position: 1, kind: 'code_block', gap_before: 'blank', markdown: MERMAID, gate: 'g1', phantom: true}),
            makeBlock({id: 'last', position: 2, gap_before: 'newline', markdown: 'Last.'})
          ]
        })
      );
      app.item.open('7');
      await waitFor(() => app.item.item !== null);

      expect(app.item.pageSegments).toEqual([
        {type: 'text', markdown: 'First.', blockIds: ['first'], gap: ''},
        {
          type: 'diagram',
          blockId: 'ghost',
          source: FLOWCHART,
          markdown: `\`\`\`mermaid\n${FLOWCHART}\n\`\`\`\n<!-- gate: g1 -->`,
          gap: '\n\n',
          phantom: true,
          gate: 'g1'
        },
        {type: 'text', markdown: 'Last.', blockIds: ['last'], gap: '\n'}
      ]);
    });
  });

  describe('the actions', () => {
    it('open() calls the action of the route', async () => {
      api.item.mockResolvedValue(makeItem());
      const store = app.item;

      store.open('7');
      await waitFor(() => store.item !== null);
      expect(app.itemRoute.data).toEqual({id: '7'});
    });

    it('open() takes a version and a hash', () => {
      const store = app.item;

      store.open('7', {hash: 'block-1'});

      expect(app.itemRoute.data).toEqual({id: '7', hash: 'block-1'});
      expect(store.anchor).toBe('block-1');
    });
  });

  describe('the texts and the groups of the page', () => {
    const MERMAID = '```mermaid\nflowchart LR\n    A --> B\n```\n';

    it('gives the blocks, the two texts and the groups', async () => {
      api.item.mockResolvedValue(
        makeItem({
          blocks: [
            makeBlock({id: 'b1', kind: 'heading', markdown: '# Title'}),
            makeBlock({id: 'b2', position: 1, gap_before: 'blank', markdown: 'The text.', gate: 'g1', phantom: true}),
            makeBlock({id: 'b3', position: 2, kind: 'list_item', gap_before: 'blank', markdown: '- one'}),
            makeBlock({id: 'b4', position: 3, kind: 'list_item', gap_before: 'newline', markdown: '- two'})
          ]
        })
      );
      const store = app.item;

      app.itemRoute.open('7');
      await waitFor(() => store.item !== null);

      expect(store.blocks.map((block) => block.id)).toEqual(['b1', 'b2', 'b3', 'b4']);
      expect(store.pageText).toBe('# Title\n\nThe text.\n\n- one\n- two\n');
      expect(store.pageTextWithMarks).toBe(
        '# Title\n\nThe text.\n<!-- gate: g1 -->\n\n- one\n- two\n'
      );
      expect(store.pageGroups).toEqual([
        {
          markdown: '# Title\n',
          blockIds: ['b1'],
          phantom: false,
          gates: [],
          segments: [{type: 'text', markdown: '# Title', blockIds: ['b1'], gap: ''}]
        },
        {
          markdown: 'The text.\n',
          blockIds: ['b2'],
          phantom: true,
          gates: ['g1'],
          segments: [{type: 'text', markdown: 'The text.', blockIds: ['b2'], gap: ''}]
        },
        {
          markdown: '- one\n- two\n',
          blockIds: ['b3', 'b4'],
          phantom: false,
          gates: [],
          segments: [{type: 'text', markdown: '- one\n- two', blockIds: ['b3', 'b4'], gap: ''}]
        }
      ]);
      // The page has no Mermaid block: the view as text is one segment, with the mark of the
      // phantom block.
      expect(store.pageSegments).toEqual([
        {
          type: 'text',
          markdown: '# Title\n\nThe text.\n<!-- gate: g1 -->\n\n- one\n- two',
          blockIds: ['b1', 'b2', 'b3', 'b4'],
          gap: ''
        }
      ]);
    });

    it('gives the pieces of the blocks of each segment, with the marks of the gates', async () => {
      api.item.mockResolvedValue(
        makeItem({
          blocks: [
            makeBlock({id: 'b1', markdown: 'First.'}),
            makeBlock({id: 'b2', position: 1, gap_before: 'blank', markdown: 'Ghost.', gate: 'g1', phantom: true}),
            makeBlock({id: 'b3', position: 2, kind: 'code_block', gap_before: 'blank', markdown: MERMAID}),
            makeBlock({id: 'b4', position: 3, gap_before: 'blank', markdown: 'Last.'})
          ]
        })
      );
      app.itemRoute.open('7');
      await waitFor(() => app.item.item !== null);

      // The join of the pieces of a segment is the Markdown of the segment. A diagram has no
      // piece. The phantom block has the line of its gate.
      expect(app.item.pageSegmentPieces).toEqual([
        [
          {id: 'b1', gap: '', markdown: 'First.'},
          {id: 'b2', gap: '\n\n', markdown: 'Ghost.\n<!-- gate: g1 -->'}
        ],
        [],
        [{id: 'b4', gap: '', markdown: 'Last.'}]
      ]);
      expect(app.item.pageSegments.map((segment) => (segment.type === 'text' ? segment.markdown : ''))).toEqual([
        'First.\n\nGhost.\n<!-- gate: g1 -->',
        '',
        'Last.'
      ]);
    });

    it('gives the pieces of each segment of text of each group, with no mark of the gate', async () => {
      api.item.mockResolvedValue(
        makeItem({
          blocks: [
            makeBlock({id: 'b1', markdown: '# Title'}),
            makeBlock({id: 'b2', position: 1, gap_before: 'blank', markdown: 'Ghost.', gate: 'g1', phantom: true}),
            makeBlock({id: 'b3', position: 2, gap_before: 'blank', markdown: 'Last.'})
          ]
        })
      );
      app.itemRoute.open('7');
      await waitFor(() => app.item.item !== null);

      // The groups cut the page at each change of the phantom flag: three groups of one
      // block. Each group has one segment of text.
      expect(app.item.pageGroupPieces).toEqual([
        [[{id: 'b1', gap: '', markdown: '# Title'}]],
        [[{id: 'b2', gap: '', markdown: 'Ghost.'}]],
        [[{id: 'b3', gap: '', markdown: 'Last.'}]]
      ]);
      expect(app.item.pageGroups.map((group) => group.blockIds)).toEqual([['b1'], ['b2'], ['b3']]);
    });

    it('gives an empty list of pieces for a diagram in the rendered view', async () => {
      api.item.mockResolvedValue(
        makeItem({
          blocks: [
            makeBlock({id: 'b1', markdown: 'First.'}),
            makeBlock({id: 'b2', position: 1, gap_before: 'blank', kind: 'code_block', markdown: MERMAID}),
            makeBlock({id: 'b3', position: 2, gap_before: 'blank', markdown: 'Last.'})
          ]
        })
      );
      app.itemRoute.open('7');
      await waitFor(() => app.item.item !== null);

      // One group, with three segments: a text, the diagram, and a text.
      expect(app.item.pageGroupPieces).toEqual([
        [[{id: 'b1', gap: '', markdown: 'First.'}], [], [{id: 'b3', gap: '', markdown: 'Last.'}]]
      ]);
      // The join of the pieces of a segment is the Markdown of the segment.
      expect(
        app.item.pageGroupPieces[0]!.map((pieces) => pieces.map((piece) => `${piece.gap}${piece.markdown}`).join(''))
      ).toEqual(app.item.pageGroups[0]!.segments.map((segment) => (segment.type === 'text' ? segment.markdown : '')));
    });
  });
});

describe('ItemStore: the filter and the sort of the relations', () => {
  /** The description with the statuses of `task` and of `memory` of the daemon. */
  const DESCRIBE: DescribeOutput = {
    ...makeDescribe(),
    kinds: [
      {
        name: 'task',
        statuses: ['Initial', 'Draft', 'Completed', 'Cancelled'],
        terminal: ['Completed', 'Cancelled'],
        fields: []
      },
      {name: 'memory', statuses: ['Active', 'Archived'], terminal: ['Archived'], fields: []}
    ]
  };

  /** A relation of the item 7. */
  function relation(
    id: number,
    row: Partial<ItemRow>,
    relation: Partial<RelationView> = {}
  ): RelationView {
    return {
      type: 'see-also',
      direction: 'out',
      other: makeRow({id, kind: 'task', status: 'Initial', title: `Item ${id}`, ...row}),
      dangling: false,
      ...relation
    };
  }

  /**
   * The relations of the item, by id of the other item:
   * 1 `Zed` (task, Initial, out), 2 `Alpha` (task, Draft, in), 3 `Beta` (task, Initial, out),
   * 4 `Gamma` (memory, Active, in), 5 `Delta` (task, Completed, out), 6 `Epsilon` (memory,
   * Archived, in), and 7 a dangling relation.
   */
  const RELATIONS: RelationView[] = [
    relation(1, {title: 'Zed', updated_at: '2026-12-01T10:00:00Z'}),
    relation(
      2,
      {title: 'Alpha', status: 'Draft', updated_at: '2026-12-03T10:00:00Z'},
      {direction: 'in'}
    ),
    relation(3, {title: 'Beta', updated_at: '2026-12-05T10:00:00Z'}, {type: 'has-plan'}),
    relation(
      4,
      {kind: 'memory', status: 'Active', title: 'Gamma', updated_at: '2026-12-04T10:00:00Z'},
      {direction: 'in'}
    ),
    relation(5, {title: 'Delta', status: 'Completed', updated_at: '2026-12-02T10:00:00Z'}),
    relation(
      6,
      {kind: 'memory', status: 'Archived', title: 'Epsilon', updated_at: '2026-12-06T10:00:00Z'},
      {direction: 'in'}
    ),
    relation(
      7,
      {title: '', status: '', updated_at: '', deleted: true},
      {direction: 'in', dangling: true}
    )
  ];

  /** The ids of the rows, in their order. */
  function ids(store: ItemStore): number[] {
    return store.relationRows.map((row) => row.other.id);
  }

  let api: ReturnType<typeof createFalseApi>;
  let app: AppStore;

  /** Opens the item 7 with its relations, after the load of the description. */
  beforeEach(async () => {
    setBrowserUrl('/items/7');
    localStorage.clear();
    api = createFalseApi();
    app = new AppStore({api});
    app.router.start();
    api.describe.mockResolvedValue(DESCRIBE);
    void app.describe.load();
    api.item.mockResolvedValue(makeItem({relations: RELATIONS}));
    app.itemRoute.open('7');
    await waitFor(() => app.item.item !== null && app.describe.output !== null);
  });

  afterEach(() => {
    app.dispose();
    vi.restoreAllMocks();
  });

  it('starts with the group open and the sort by the title', () => {
    expect(app.item.relationStatusGroup).toBe('open');
    expect(app.item.relationKindFilter).toBe('');
    expect(app.item.relationSortKey).toBe('title');
    expect(app.item.relationSortDirection).toBe('asc');
    // The empty title of the dangling relation comes first. The terminal statuses are not there.
    expect(ids(app.item)).toEqual([7, 2, 3, 4, 1]);
  });

  it('shows only the terminal statuses with the group done, and each relation with all', () => {
    app.item.setRelationStatusGroup('done');
    expect(ids(app.item)).toEqual([5, 6]);

    app.item.setRelationStatusGroup('all');
    // By title: Delta and Epsilon come before Gamma and Zed.
    expect(ids(app.item)).toEqual([7, 2, 3, 5, 6, 4, 1]);
  });

  it('hides a status after a click on its checkbox, and keeps a status that describe does not know', () => {
    app.item.toggleRelationStatus('Initial');
    expect(app.item.relationHiddenList).toEqual(['Initial']);
    expect(ids(app.item)).toEqual([7, 2, 4]);

    app.item.toggleRelationStatus('Initial');
    expect(app.item.relationHiddenList).toEqual([]);
    expect(ids(app.item)).toEqual([7, 2, 3, 4, 1]);
  });

  it('checks each checkbox again when the group changes', () => {
    app.item.toggleRelationStatus('Initial');
    app.item.setRelationStatusGroup('done');
    expect(app.item.relationHiddenList).toEqual([]);
    expect(ids(app.item)).toEqual([5, 6]);
  });

  it('does nothing when the group does not change', () => {
    app.item.toggleRelationStatus('Initial');
    app.item.setRelationStatusGroup('open');
    expect(app.item.relationHiddenList).toEqual(['Initial']);
  });

  it('shows only the kind of the filter', () => {
    app.item.setRelationKind('memory');
    expect(app.item.relationKindFilter).toBe('memory');
    expect(ids(app.item)).toEqual([4]);

    app.item.setRelationKind('task');
    expect(ids(app.item)).toEqual([7, 2, 3, 1]);
  });

  it('gives each kind for a kind that describe does not know', () => {
    app.item.setRelationKind('ticket');
    expect(app.item.relationKindFilter).toBe('');
    expect(ids(app.item)).toEqual([7, 2, 3, 4, 1]);
  });

  it('sorts by the status, with the newest first in each status, and reverses the order after a second click', () => {
    app.item.setRelationSort('status');
    // `Active` is at the position 0 of memory, as `Initial` at the position 0 of task: the four
    // are at the same level, the newest first. Then Draft (Alpha). The unknown status of the
    // dangling relation is last.
    expect(ids(app.item)).toEqual([3, 4, 1, 2, 7]);

    app.item.setRelationSort('status');
    expect(app.item.relationSortDirection).toBe('desc');
    expect(ids(app.item)).toEqual([7, 2, 3, 4, 1]);
  });

  it('sorts by the time from the newest at the first click, and by the oldest at the second', () => {
    app.item.setRelationSort('updated');
    expect(app.item.relationSortDirection).toBe('desc');
    expect(ids(app.item)).toEqual([3, 4, 2, 1, 7]);

    app.item.setRelationSort('updated');
    expect(app.item.relationSortDirection).toBe('asc');
    expect(ids(app.item)).toEqual([7, 1, 2, 4, 3]);
  });

  it('sorts by the direction, out before in, with the newest first in each direction', () => {
    app.item.setRelationSort('direction');
    expect(ids(app.item)).toEqual([3, 1, 4, 2, 7]);
  });

  it('sorts by the kind and by the type', () => {
    app.item.setRelationSort('kind');
    // The tasks, the newest first (the dangling relation is the oldest), then the memory.
    expect(ids(app.item)).toEqual([3, 2, 1, 7, 4]);

    app.item.setRelationSort('type');
    // `has-plan` before `see-also`; in `see-also`, the newest first.
    expect(ids(app.item)).toEqual([3, 4, 2, 1, 7]);
  });

  it('gives the statuses of the popup for the group, in the order of describe', () => {
    expect(app.item.relationStatusOptions).toEqual([
      {status: 'Initial', kind: 'task'},
      {status: 'Draft', kind: 'task'},
      {status: 'Active', kind: 'memory'}
    ]);

    app.item.setRelationStatusGroup('done');
    expect(app.item.relationStatusOptions).toEqual([
      {status: 'Completed', kind: 'task'},
      {status: 'Archived', kind: 'memory'}
    ]);

    app.item.setRelationStatusGroup('all');
    expect(app.item.relationStatusOptions.map((option) => option.status)).toEqual([
      'Initial',
      'Draft',
      'Completed',
      'Active',
      'Archived'
    ]);
  });

  it('gives the kinds of the table in the order of describe', () => {
    expect(app.item.relationKinds).toEqual(['task', 'memory']);
  });

  it('sets the filter and the sort to their default values', () => {
    app.item.setRelationStatusGroup('all');
    app.item.toggleRelationStatus('Draft');
    app.item.setRelationKind('memory');
    app.item.setRelationSort('updated');

    app.item.resetRelationFilter();

    expect(app.item.relationStatusGroup).toBe('open');
    expect(app.item.relationHiddenList).toEqual([]);
    expect(app.item.relationKind).toBe('');
    expect(app.item.relationSortKey).toBe('title');
    expect(app.item.relationSortDirection).toBe('asc');
    expect(ids(app.item)).toEqual([7, 2, 3, 4, 1]);
  });

  it('keeps the choice in the preferences, and does not change the URL', () => {
    app.item.setRelationStatusGroup('all');
    app.item.toggleRelationStatus('Draft');
    app.item.setRelationKind('memory');
    app.item.setRelationSort('updated');

    expect(localStorage.getItem('nazarick.relations.statusGroup')).toBe('all');
    expect(localStorage.getItem('nazarick.relations.hiddenStatuses')).toBe('["Draft"]');
    expect(localStorage.getItem('nazarick.relations.kind')).toBe('memory');
    expect(localStorage.getItem('nazarick.relations.sortKey')).toBe('updated');
    expect(localStorage.getItem('nazarick.relations.sortDirection')).toBe('desc');
    expect(window.location.search).toBe('');
  });

  it('reads the choice of the preferences in a new store', () => {
    app.item.setRelationStatusGroup('all');
    app.item.toggleRelationStatus('Draft');
    app.item.setRelationKind('memory');
    app.item.setRelationSort('updated');

    const store = new ItemStore({app, api});
    expect(store.relationStatusGroup).toBe('all');
    expect(store.relationHiddenList).toEqual(['Draft']);
    expect(store.relationKindFilter).toBe('memory');
    expect(store.relationSortKey).toBe('updated');
    expect(store.relationSortDirection).toBe('desc');
  });

  it('gives the default for a preference that is not valid', () => {
    localStorage.setItem('nazarick.relations.statusGroup', 'nope');
    localStorage.setItem('nazarick.relations.hiddenStatuses', 'not a JSON list');
    localStorage.setItem('nazarick.relations.kind', 'ticket');
    localStorage.setItem('nazarick.relations.sortKey', 'priority');
    localStorage.setItem('nazarick.relations.sortDirection', 'up');
    const store = new ItemStore({app, api});
    expect(store.relationStatusGroup).toBe('open');
    expect(store.relationHiddenList).toEqual([]);
    expect(store.relationKind).toBe('ticket');
    expect(store.relationKindFilter).toBe('');
    expect(store.relationSortKey).toBe('title');
    expect(store.relationSortDirection).toBe('asc');

    localStorage.setItem('nazarick.relations.hiddenStatuses', '[1, "Draft", 2]');
    expect(new ItemStore({app, api}).relationHiddenList).toEqual(['Draft']);
  });

  it('joins a relation that is in the two directions in one row with the direction both', async () => {
    // The items 1 and 2 have `see-also` in the two directions, and the item 3 has `has-plan`
    // in the two directions. The item 8 is new.
    api.item.mockResolvedValue(
      makeItem({
        relations: [
          ...RELATIONS,
          relation(1, {}, {direction: 'in'}),
          relation(2, {}, {direction: 'out'}),
          relation(3, {}, {direction: 'in', type: 'has-plan'}),
          relation(8, {title: 'New'})
        ]
      })
    );
    void app.item.load('7');
    await waitFor(() => app.item.item?.relations.length === 11);

    expect(app.item.relationMerged).toHaveLength(8);
    expect(app.item.relationMerged.map((row) => `${row.other.id}:${row.direction}`)).toEqual([
      '1:both',
      '2:both',
      '3:both',
      '4:in',
      '5:out',
      '6:in',
      '7:in',
      '8:out'
    ]);
    expect(ids(app.item)).toEqual([7, 2, 3, 4, 8, 1]);

    // The sort by the direction: out, then both, then in. The newest is first in each.
    app.item.setRelationSort('direction');
    expect(ids(app.item)).toEqual([8, 3, 2, 1, 4, 7]);
  });
});
