import {describe, it, expect, afterEach, vi} from 'vitest';
import {fireEvent, render, within, type RenderResult} from '@testing-library/svelte';

import ItemPage from './ItemPage.svelte';
import {ApiError} from '../api/nazarickApi.js';
import {appContext, clickEvent, endTestApp, selectText, settle, startTestApp, textRange} from './componentTestHelpers.js';
import {makeBlock, makeItem, makeRow} from '../../stores/testHelpers.js';
import type {AppStore} from '../../stores/AppStore.js';
import type {FalseApi} from '../../stores/testHelpers.js';
import type {ItemFull} from '../api/schemas.js';
import type {Comment} from '../comments/anchor.js';

describe('ItemPage', () => {
  let app: AppStore;
  let api: FalseApi;

  function start(url = '/items/7'): void {
    ({app, api} = startTestApp(url));
  }

  afterEach(() => {
    endTestApp(app);
    localStorage.clear();
    vi.restoreAllMocks();
  });

  it('shows the boxes of the blocks by default, and the whole page after setView', async () => {
    start();
    api.item.mockResolvedValue(
      makeItem({
        blocks: [
          makeBlock({id: 'aaaa', markdown: 'First.'}),
          makeBlock({id: 'bbbb', position: 1, markdown: 'Second.'})
        ]
      })
    );

    const screen = render(ItemPage, {context: appContext(app)});
    await settle(() => app.item.item !== null);

    // The system fields, the fields and the relations.
    expect(screen.getByRole('heading', {level: 1}).textContent).toBe('The memory index');
    expect(screen.getByText('memory-index').tagName).toBe('DD');
    expect(screen.getByRole('heading', {name: 'Relations'})).toBeTruthy();
    // The item has no relation. The status is a badge.
    expect(screen.getByText('This item has no relation.')).toBeTruthy();
    expect(screen.container.querySelector('dl.system .status-badge')!.textContent?.trim()).toBe('active');
    // The count of the tokens of the page is a system field.
    const terms = [...screen.container.querySelectorAll('dl.system dt')];
    const tokens = terms.find((term) => term.textContent?.trim() === 'tokens');
    expect(tokens?.nextElementSibling?.textContent).toBe('57');

    // The view by blocks: one box per block, with its id and its origin.
    const first = screen.container.querySelector('#block-aaaa');
    expect(first).toBeTruthy();
    expect(first!.querySelector('pre')!.textContent).toBe('First.');
    expect(first!.querySelector('.origin')!.textContent).toBe('origin: human');
    expect(screen.container.querySelector('#block-bbbb')).toBeTruthy();
    expect(screen.container.querySelector('pre.page-text')).toBeNull();

    // The current choice of the two toggles is visible. `Rendered` is disabled by blocks.
    expect(screen.getByRole('button', {name: 'Blocks'}).getAttribute('aria-pressed')).toBe('true');
    expect(screen.getByRole('button', {name: 'Whole page'}).getAttribute('aria-pressed')).toBe(
      'false'
    );
    expect((screen.getByRole('button', {name: 'Rendered'}) as HTMLButtonElement).disabled).toBe(true);

    app.item.setView('page');
    await settle(() => app.item.view === 'page');

    // The whole page: the two blocks as one text. The boxes are gone.
    expect(screen.container.querySelector('#block-aaaa')).toBeNull();
    expect(screen.container.querySelector('pre.page-text')!.textContent).toBe('First.\nSecond.');
    expect(screen.getByRole('button', {name: 'Whole page'}).getAttribute('aria-pressed')).toBe(
      'true'
    );
    expect((screen.getByRole('button', {name: 'Rendered'}) as HTMLButtonElement).disabled).toBe(false);
    expect(window.location.search).toBe('?view=page');
    // The change of a toggle does not load the item again.
    expect(api.item).toHaveBeenCalledTimes(1);
  });

  it('shows the page as rendered HTML after setRender', async () => {
    start();
    api.item.mockResolvedValue(
      makeItem({
        blocks: [
          makeBlock({id: 'aaaa', markdown: '**text**'}),
          makeBlock({id: 'bbbb', position: 1, gap_before: 'blank', markdown: '<script>'})
        ]
      })
    );

    const screen = render(ItemPage, {context: appContext(app)});
    await settle(() => app.item.item !== null);
    app.item.setView('page');
    await settle(() => app.item.view === 'page');

    // The rendered view is off: the Markdown is text.
    expect(screen.container.querySelector('div.markdown')).toBeNull();

    app.item.setRender('html');
    await settle(() => app.item.render === 'html');

    const groups = screen.container.querySelectorAll('div.markdown');
    // One group: the two blocks have the same `phantom` flag (not phantom).
    expect(groups).toHaveLength(1);
    expect(groups[0]!.querySelector('strong')!.textContent).toBe('text');
    expect(groups[0]!.textContent).toContain('<script>');
    expect(screen.container.querySelector('script')).toBeNull();
    expect(window.location.search).toBe('?view=page&render=html');
  });

  it('marks a phantom block in the two views, with the line of the gate in the text view', async () => {
    start();
    api.item.mockResolvedValue(
      makeItem({
        blocks: [
          makeBlock({id: 'plain', markdown: 'Visible.'}),
          makeBlock({
            id: 'ghost',
            position: 1,
            markdown: 'Only for the branch.',
            gate: 'g1',
            phantom: true,
            phantom_for_you: true
          })
        ]
      })
    );

    const screen = render(ItemPage, {context: appContext(app)});
    await settle(() => app.item.item !== null);

    // The view by blocks: the class on the box, the gate in the header.
    const ghost = screen.container.querySelector('#block-ghost');
    expect(ghost!.classList.contains('phantom')).toBe(true);
    expect(ghost!.querySelector('.gate')!.textContent).toBe('gate: g1');
    expect(screen.container.querySelector('#block-plain')!.classList.contains('phantom')).toBe(
      false
    );

    // The whole page as text: the mark after the block.
    app.item.setView('page');
    await settle(() => app.item.view === 'page');
    const text = screen.container.querySelector('pre.page-text')!.textContent!;
    expect(text).toContain('<!-- gate: g1 -->');
    expect(text).toBe('Visible.\nOnly for the branch.\n<!-- gate: g1 -->');

    // The whole page as HTML: the class on the group, with the label of the gate.
    app.item.setRender('html');
    await settle(() => app.item.render === 'html');
    const groups = screen.container.querySelectorAll('div.markdown');
    expect(groups).toHaveLength(2);
    expect(groups[1]!.classList.contains('phantom')).toBe(true);
    expect(groups[1]!.querySelector('.gate')!.textContent).toBe('gate: g1');
    expect(groups[0]!.classList.contains('phantom')).toBe(false);
  });

  it('says that the page has no block', async () => {
    start();
    api.item.mockResolvedValue(makeItem({blocks: []}));

    const screen = render(ItemPage, {context: appContext(app)});
    await settle(() => app.item.item !== null);

    expect(screen.getByText('The page has no block.')).toBeTruthy();
  });

  it('shows the relations in one table, with the marks of a deleted or a missing item', async () => {
    start();
    const relations: ItemFull['relations'] = [
      {type: 'see-also', direction: 'out', other: makeRow({id: 8, title: 'Conventions'}), dangling: false},
      {
        type: 'see-also',
        direction: 'out',
        other: makeRow({id: 9, title: 'Old', deleted: true}),
        dangling: false
      },
      {type: 'parent', direction: 'in', other: makeRow({id: 10, title: 'The plan'}), dangling: false},
      {type: 'child', direction: 'in', other: makeRow({id: 11, title: ''}), dangling: true}
    ];
    // The API answers with the id of the request: the URL keeps the digits of that id.
    api.item.mockImplementation((id) =>
      Promise.resolve(makeItem({id: Number(id), relations, fields: {priority: 'high'}}))
    );

    const screen = render(ItemPage, {context: appContext(app)});
    await settle(() => app.item.item !== null);

    expect(screen.getByText('"high"').tagName).toBe('CODE');

    // The table, by title: the empty title of the missing item is first. The two directions
    // are in the same table.
    const table = screen.container.querySelector('table.relations-table')!;
    const titles = [...table.querySelectorAll('tbody td.title')].map((cell) => cell.textContent?.trim());
    expect(titles).toEqual(['missing item', '#8 Conventions', '#9 Old deleted', '#10 The plan']);
    const directions = [...table.querySelectorAll('tbody td.direction')].map((cell) => cell.textContent);
    expect(directions).toEqual(['in', 'out', 'out', 'in']);
    expect(table.querySelector('.deleted')!.textContent).toBe('deleted');
    expect(table.querySelector('.dangling')!.textContent).toBe('missing item');
    // The missing item has no status, no kind and no time.
    expect(table.querySelectorAll('tbody td.status .status-badge')).toHaveLength(3);
    expect(table.querySelectorAll('tbody td.kind')).toHaveLength(4);
    expect(screen.getByText('4 of 4 relations')).toBeTruthy();
    expect(screen.getByRole('link', {name: '#8 Conventions'}).getAttribute('href')).toBe('/items/8');

    await fireEvent.click(screen.getByRole('link', {name: '#8 Conventions'}));
    expect(window.location.pathname).toBe('/items/8');
  });

  it('says that an old version has no relations', async () => {
    start('/items/7/versions/2');
    api.itemVersion.mockResolvedValue(makeItem({version: 2}));

    const screen = render(ItemPage, {context: appContext(app)});
    await settle(() => app.item.item !== null);

    expect(screen.getByText('This version has no relations.')).toBeTruthy();
    expect(screen.container.querySelector('table.relations-table')).toBeNull();
  });

  it('opens the history of the item', async () => {
    start();
    api.item.mockResolvedValue(makeItem());

    const screen = render(ItemPage, {context: appContext(app)});
    await settle(() => app.item.item !== null);

    expect(screen.getByRole('link', {name: 'History'}).getAttribute('href')).toBe('/items/7/history');
    await fireEvent.click(screen.getByRole('link', {name: 'History'}));

    expect(app.historyRoute.data).toEqual({id: '7'});
    expect(window.location.pathname).toBe('/items/7/history');
  });

  it('a plain click on a link of the rendered page opens the item with no reload', async () => {
    start('/items/7?view=page&render=html');
    api.item.mockImplementation((id) =>
      Promise.resolve(
        makeItem({
          id: Number(id),
          blocks: [makeBlock({markdown: 'See [the other item](/items/8) and [a site](https://example.com).'})]
        })
      )
    );

    const screen = render(ItemPage, {context: appContext(app)});
    await settle(() => app.item.item !== null);
    const pushState = vi.spyOn(window.history, 'pushState');
    pushState.mockClear();

    const link = screen.getByRole('link', {name: 'the other item'});
    expect(link.getAttribute('href')).toBe('/items/8');

    // The click is prevented: the browser does not load the page. The router adds an entry.
    expect(clickEvent(link).defaultPrevented).toBe(true);
    expect(pushState).toHaveBeenCalledTimes(1);
    expect(String(pushState.mock.calls[0]![2])).toBe('/items/8');
    expect(app.itemRoute.data).toEqual({id: '8', hash: ''});

    // A link to another site stays with the browser.
    expect(clickEvent(screen.getByRole('link', {name: 'a site'})).defaultPrevented).toBe(false);
  });

  it('scrolls to the block of the anchor one time', async () => {
    start('/items/7#block-bbbb');
    api.item.mockResolvedValue(
      makeItem({
        blocks: [makeBlock({id: 'aaaa'}), makeBlock({id: 'bbbb', position: 1})]
      })
    );

    const screen = render(ItemPage, {context: appContext(app)});
    await settle(() => app.item.item !== null);

    // The anchor is the hash of the URL: the id of the element of the block.
    expect(app.item.anchor).toBe('block-bbbb');
    expect(screen.container.querySelector('#block-bbbb')!.classList.contains('target')).toBe(true);
    expect(screen.container.querySelector('#block-aaaa')!.classList.contains('target')).toBe(false);
  });

  describe('VersionBanner', () => {
    /** Loads the current version, then the old version `version`. */
    async function openAtVersion(version: number): Promise<void> {
      api.item.mockResolvedValue(makeItem({version: 3, updated_at: '2026-12-03T10:00:00Z'}));
      api.itemVersion.mockResolvedValue(
        makeItem({version, updated_at: `2026-12-0${version}T10:00:00Z`})
      );
      app.itemRoute.openVersion(version);
      await settle(() => app.item.item?.version === version && !app.item.loading);
    }

    it('shows nothing on the current version', async () => {
      start();
      api.item.mockResolvedValue(makeItem());

      const screen = render(ItemPage, {context: appContext(app)});
      await settle(() => app.item.item !== null);

      expect(screen.container.querySelector('.version-banner')).toBeNull();
    });

    it('shows the version, the time of that state, the note and the two links', async () => {
      start();
      const screen = render(ItemPage, {context: appContext(app)});
      await settle(() => app.item.item !== null);
      await openAtVersion(2);
      const replaceState = vi.spyOn(window.history, 'replaceState');
      const pushState = vi.spyOn(window.history, 'pushState');
      replaceState.mockClear();
      pushState.mockClear();

      const banner = screen.container.querySelector('.version-banner')!;
      expect(banner.textContent).toContain('Version 2 of 3');
      expect(banner.textContent).toContain(
        'The relations and the flags of the gates are not shown for an old version.'
      );
      expect(banner.querySelector('time')!.getAttribute('datetime')).toBe('2026-12-02T10:00:00Z');
      const previous = screen.getByRole('link', {name: 'Previous version'});
      const next = screen.getByRole('link', {name: 'Next version'});
      expect(previous.getAttribute('href')).toBe('/items/7/versions/1');
      expect(next.getAttribute('href')).toBe('/items/7/versions/3');
      expect(previous.getAttribute('data-router')).toBe('replace');

      // A plain click replaces the entry, as before: the history of the browser gets no entry.
      expect(clickEvent(previous).defaultPrevented).toBe(true);
      expect(String(replaceState.mock.calls[0]![2])).toBe('/items/7/versions/1');
      expect(pushState).not.toHaveBeenCalled();
      expect(app.itemRoute.data).toEqual({id: '7', version: 1, hash: ''});
      expect(window.location.pathname).toBe('/items/7/versions/1');
    });

    it('the links of the versions keep the two toggles', async () => {
      start('/items/7?view=page&render=text');
      const screen = render(ItemPage, {context: appContext(app)});
      await settle(() => app.item.item !== null);
      await openAtVersion(2);

      expect(screen.getByRole('link', {name: 'Next version'}).getAttribute('href')).toBe(
        '/items/7/versions/3?view=page&render=text'
      );
      await openAtVersion(3);
      expect(screen.getByRole('link', {name: 'Current version'}).getAttribute('href')).toBe(
        '/items/7?view=page&render=text'
      );
    });

    it('the browser keeps the click with a modifier key: the version opens in a new tab', async () => {
      start();
      const screen = render(ItemPage, {context: appContext(app)});
      await settle(() => app.item.item !== null);
      await openAtVersion(2);

      const next = screen.getByRole('link', {name: 'Next version'});

      expect(clickEvent(next, {metaKey: true}).defaultPrevented).toBe(false);
      expect(app.itemRoute.data).toEqual({id: '7', version: 2, replaceCounter: 1});
    });

    it('gives no link to the version before on the version 1', async () => {
      start();
      const screen = render(ItemPage, {context: appContext(app)});
      await settle(() => app.item.item !== null);
      await openAtVersion(1);

      expect(screen.queryByRole('link', {name: 'Previous version'})).toBeNull();
      expect(screen.getByText('Previous version').getAttribute('aria-disabled')).toBe('true');
    });

    it('gives the link Current version on the latest version', async () => {
      start();
      const screen = render(ItemPage, {context: appContext(app)});
      await settle(() => app.item.item !== null);
      await openAtVersion(3);
      const pushState = vi.spyOn(window.history, 'pushState');
      pushState.mockClear();

      expect(screen.container.querySelector('.version-banner')!.textContent).toContain(
        'Version 3 of 3'
      );
      const current = screen.getByRole('link', {name: 'Current version'});
      expect(screen.queryByRole('link', {name: 'Next version'})).toBeNull();
      expect(current.getAttribute('href')).toBe('/items/7');
      expect(current.getAttribute('data-router')).toBeNull();

      // A plain click adds an entry.
      await fireEvent.click(current);

      expect(pushState).toHaveBeenCalledTimes(1);
      expect(app.itemRoute.data).toEqual({id: '7', hash: ''});
      expect(window.location.pathname).toBe('/items/7');
    });
  });

  describe('Copy page', () => {
    it('copies the Markdown of the page without the marks', async () => {
      start();
      const writeText = vi.fn().mockResolvedValue(undefined);
      Object.defineProperty(navigator, 'clipboard', {
        value: {writeText},
        configurable: true
      });
      api.item.mockResolvedValue(
        makeItem({
          blocks: [makeBlock({markdown: 'One.'}), makeBlock({id: 'ghost', position: 1, gate: 'g1', phantom: true})]
        })
      );

      const screen = render(ItemPage, {context: appContext(app)});
      await settle(() => app.item.item !== null);
      app.item.setView('page');
      await settle(() => app.item.view === 'page');

      // The page shows the mark, the copy does not.
      expect(screen.container.querySelector('pre.page-text')!.textContent).toContain('<!-- gate: g1 -->');
      await fireEvent.click(screen.getByRole('button', {name: 'Copy page'}));
      await settle(() => screen.getByRole('button', {name: 'Copied'}) !== null);

      expect(writeText).toHaveBeenCalledTimes(1);
      expect(writeText).toHaveBeenCalledWith('One.\nThe text.\n');
    });

    it('is disabled when the clipboard is not available', async () => {
      start();
      Object.defineProperty(navigator, 'clipboard', {value: undefined, configurable: true});
      api.item.mockResolvedValue(makeItem());

      const screen = render(ItemPage, {context: appContext(app)});
      await settle(() => app.item.item !== null);
      app.item.setView('page');
      await settle(() => app.item.view === 'page');

      expect((screen.getByRole('button', {name: 'Copy page'}) as HTMLButtonElement).disabled).toBe(true);
    });
  });

  describe('the id of the item', () => {
    it('copies the reference of the id and shows Copied', async () => {
      start();
      const writeText = vi.fn().mockResolvedValue(undefined);
      Object.defineProperty(navigator, 'clipboard', {
        value: {writeText},
        configurable: true
      });
      api.item.mockResolvedValue(makeItem());

      const screen = render(ItemPage, {context: appContext(app)});
      await settle(() => app.item.item !== null);

      // The id is a button in the system fields. The other fields do not change.
      const system = within(screen.container.querySelector('dl.system')!);
      const id = system.getByTitle('Copy #7');
      expect(id.tagName).toBe('BUTTON');
      expect(id.textContent?.trim()).toBe('7');
      expect(screen.getByText('memory-index').tagName).toBe('DD');

      await fireEvent.click(id);
      await settle(() => system.queryByRole('button', {name: 'Copied'}) !== null);

      expect(writeText).toHaveBeenCalledTimes(1);
      expect(writeText).toHaveBeenCalledWith('#7');
    });

    it('is disabled when the clipboard is not available', async () => {
      start();
      Object.defineProperty(navigator, 'clipboard', {value: undefined, configurable: true});
      api.item.mockResolvedValue(makeItem());

      const screen = render(ItemPage, {context: appContext(app)});
      await settle(() => app.item.item !== null);

      const system = within(screen.container.querySelector('dl.system')!);
      expect((system.getByTitle('Copy #7') as HTMLButtonElement).disabled).toBe(true);
    });
  });

  it('shows the error of a load', async () => {
    start('/items/99');
    api.item.mockRejectedValue(new ApiError('not_found', 'No item has the id 99.'));

    const screen = render(ItemPage, {context: appContext(app)});
    await settle(() => app.item.error !== null);

    const alert = screen.getByRole('alert');
    expect(alert.textContent).toContain('not_found');
    expect(alert.textContent).toContain('No item has the id 99.');
    expect(screen.container.querySelector('.block')).toBeNull();
  });

  describe('the Mermaid diagrams', () => {
    const FLOWCHART = 'flowchart LR\n    A --> B';
    const MERMAID = `\`\`\`mermaid\n${FLOWCHART}\n\`\`\`\n`;

    /**
     * Starts the page with the diagram. `newApp` is `true` when the test calls it one time
     * (it makes the application); else the test has its application.
     */
    function startWithDiagram(id = 7): ItemFull {
      const item = makeItem({
        id,
        blocks: [
          makeBlock({id: 'first', markdown: 'First.'}),
          makeBlock({id: 'graph', position: 1, gap_before: 'blank', kind: 'code_block', markdown: MERMAID}),
          makeBlock({id: 'last', position: 2, gap_before: 'blank', markdown: 'Last.'})
        ]
      });
      api.item.mockResolvedValue(item);
      return item;
    }

    /** The SVG of the false Mermaid in the page. */
    function svgs(screen: {container: HTMLElement}): Element[] {
      return [...screen.container.querySelectorAll('svg[data-mermaid]')];
    }

    it('shows the toggle Diagrams on a page that has a Mermaid block only', async () => {
      start();
      api.item.mockResolvedValue(makeItem());
      const screen = render(ItemPage, {context: appContext(app)});
      await settle(() => app.item.item !== null);

      expect(screen.queryByRole('group', {name: 'Diagrams'})).toBeNull();

      startWithDiagram(8);
      app.item.open('8');
      await settle(() => app.item.item?.id === 8);

      const toggle = screen.getByRole('group', {name: 'Diagrams'});
      expect(toggle.querySelector('[aria-pressed="true"]')!.textContent!.trim()).toBe('Source');
      expect(screen.getByRole('group', {name: 'Render'})).toBeTruthy();
    });

    it('setDiagrams() writes the URL after the two other toggles, and does not load the item again', async () => {
      start();
      startWithDiagram();
      const screen = render(ItemPage, {context: appContext(app)});
      await settle(() => app.item.item !== null);

      // The default is the source: the Mermaid text, and no SVG.
      expect(svgs(screen)).toHaveLength(0);
      expect(screen.container.querySelector('#block-graph pre.mermaid-source')!.textContent).toBe(MERMAID);

      app.item.setView('page');
      app.item.setRender('html');
      app.item.setDiagrams('rendered');
      await settle(() => app.item.diagrams === 'rendered');

      expect(window.location.search).toBe('?view=page&render=html&diagrams=rendered');
      expect(localStorage.getItem('nazarick.diagrams')).toBe('rendered');
      expect(api.item).toHaveBeenCalledTimes(1);
      expect(svgs(screen)).toHaveLength(1);
      expect(screen.getByRole('group', {name: 'Diagrams'}).querySelector('[aria-pressed="true"]')!.textContent!.trim()).toBe(
        'Rendered'
      );
    });

    it('shows the diagram in the box of the Mermaid block, and the text in the other boxes', async () => {
      start();
      startWithDiagram();
      const screen = render(ItemPage, {context: appContext(app)});
      await settle(() => app.item.item !== null);
      app.item.setDiagrams('rendered');
      await settle(() => svgs(screen).length === 1);

      expect(screen.container.querySelector('#block-graph svg[data-mermaid]')).toBeTruthy();
      expect(screen.container.querySelector('#block-first pre')!.textContent).toBe('First.');
      expect(screen.container.querySelector('#block-last pre')!.textContent).toBe('Last.');
      // The source is under the diagram, in a collapsed details.
      const details = screen.container.querySelector('#block-graph details.mermaid-source') as HTMLDetailsElement;
      expect(details.open).toBe(false);
      expect(details.querySelector('pre')!.textContent).toBe(MERMAID);
    });

    it('shows the diagram between the two texts in the view as text', async () => {
      start();
      startWithDiagram();
      const screen = render(ItemPage, {context: appContext(app)});
      await settle(() => app.item.item !== null);
      app.item.setView('page');
      await settle(() => app.item.view === 'page');

      // The Mermaid text in place of the diagram, and no SVG. The Markdown of a segment
      // has no line break at its end.
      const texts = screen.container.querySelectorAll('pre.page-text');
      expect([...texts].map((pre) => pre.textContent)).toEqual(['First.', 'Last.']);
      expect(screen.container.querySelector('pre.mermaid-source')!.textContent).toBe(MERMAID.trimEnd());

      app.item.setDiagrams('rendered');
      await settle(() => svgs(screen).length === 1);

      const page = screen.container.querySelector('div.page.text')!;
      expect([...page.children].map((child) => child.className)).toEqual([
        'page-text',
        'mermaid',
        'page-text'
      ]);
    });

    it('shows the diagram in the rendered view', async () => {
      start();
      startWithDiagram();
      const screen = render(ItemPage, {context: appContext(app)});
      await settle(() => app.item.item !== null);
      app.item.setView('page');
      app.item.setRender('html');
      await settle(() => app.item.view === 'page' && app.item.render === 'html');

      // The source in the box of the diagram, inside the one group of the page. The Mermaid
      // text is not a code block of the rendered Markdown.
      expect(screen.container.querySelectorAll('div.markdown')).toHaveLength(1);
      expect(screen.container.querySelector('code.language-mermaid')).toBeNull();
      expect(screen.container.querySelector('div.markdown pre.mermaid-source')!.textContent).toContain(FLOWCHART);

      app.item.setDiagrams('rendered');
      await settle(() => svgs(screen).length === 1);

      const group = screen.container.querySelector('div.markdown')!;
      expect(group.querySelector('p')!.textContent).toBe('First.');
      expect(group.querySelector('svg[data-mermaid]')).toBeTruthy();
      expect([...group.querySelectorAll('p')].map((p) => p.textContent)).toEqual(['First.', 'Last.']);
    });

    it('marks a phantom diagram with its gate in the two views of the whole page', async () => {
      start();
      const item = startWithDiagram();
      item.blocks[1] = {...item.blocks[1]!, gate: 'g1', phantom: true, phantom_for_you: true};
      api.item.mockResolvedValue(item);
      const screen = render(ItemPage, {context: appContext(app)});
      await settle(() => app.item.item !== null);
      app.item.setView('page');
      app.item.setDiagrams('rendered');
      await settle(() => app.item.view === 'page');

      // The view as text: the box has the class and the label.
      const inText = screen.container.querySelector('div.page.text .mermaid')!;
      expect(inText.classList.contains('phantom')).toBe(true);
      expect(inText.querySelector('.gate')!.textContent).toBe('gate: g1');

      app.item.setRender('html');
      await settle(() => app.item.render === 'html');

      // The rendered view: the group of the phantom block is its own group.
      const groups = screen.container.querySelectorAll('div.markdown');
      expect(groups).toHaveLength(3);
      expect(groups[1]!.classList.contains('phantom')).toBe(true);
      expect(groups[1]!.querySelector('svg[data-mermaid]')).toBeTruthy();
      expect(groups[1]!.querySelector('.gate')!.textContent).toBe('gate: g1');
    });

    it('the local change of one diagram writes neither the URL nor the storage, and goes away with the page', async () => {
      start();
      startWithDiagram();
      const screen = render(ItemPage, {context: appContext(app)});
      await settle(() => app.item.item !== null);

      // The page is `Source`: the toggle of the diagram renders this diagram only.
      await fireEvent.click(within(screen.getByRole('group', {name: 'Diagram graph'})).getByRole('button', {name: 'Rendered'}));
      await settle(() => svgs(screen).length === 1);
      expect(window.location.search).toBe('');
      expect(localStorage.getItem('nazarick.diagrams')).toBeNull();

      // The toggle of the page does not change a diagram that has a local change.
      await fireEvent.click(screen.getByRole('group', {name: 'Diagrams'}).querySelector('button:nth-child(2)')!);
      await settle(() => app.item.diagrams === 'rendered');
      expect(svgs(screen)).toHaveLength(1);
      await fireEvent.click(screen.getByRole('group', {name: 'Diagrams'}).querySelector('button:nth-child(1)')!);
      await settle(() => app.item.diagrams === 'source');
      expect(svgs(screen)).toHaveLength(1);

      // `Source` on the diagram removes its local change.
      await fireEvent.click(within(screen.getByRole('group', {name: 'Diagram graph'})).getByRole('button', {name: 'Source'}));
      await settle(() => svgs(screen).length === 0);

      // A local change, then another page: the change is gone when the page comes back.
      await fireEvent.click(within(screen.getByRole('group', {name: 'Diagram graph'})).getByRole('button', {name: 'Rendered'}));
      await settle(() => svgs(screen).length === 1);
      api.item.mockResolvedValue(makeItem({id: 8}));
      app.item.open('8');
      await settle(() => app.item.item?.id === 8);
      startWithDiagram();
      app.item.open('7');
      await settle(() => app.item.item?.id === 7);

      expect(svgs(screen)).toHaveLength(0);
      expect(window.location.search).toBe('');
    });
  });

  describe('Comments', () => {
    const SENTENCE = 'A popup opens. The popup has a field for the comment.';
    /** A page with a paragraph and a second block. */
    const PAGE = [
      makeBlock({id: 'gscbg2l0', markdown: SENTENCE}),
      makeBlock({id: 'second', position: 1, markdown: 'The second block.'})
    ];
    /** A page with a paragraph and a table of two rows (the header has the line of its separators). */
    const TABLE = [
      makeBlock({id: 'gscbg2l0', markdown: SENTENCE}),
      makeBlock({id: 'head', position: 1, kind: 'table_row', gap_before: 'blank', markdown: '| A | B |\n|---|---|\n'}),
      makeBlock({id: 'row1', position: 2, kind: 'table_row', markdown: '| One | Two |'})
    ];

    /** A comment with the values of a test. */
    function comment(overrides: Partial<Comment> = {}): Comment {
      return {
        id: 'c1',
        itemId: 7,
        blockId: 'gscbg2l0',
        quote: 'popup opens',
        before: 'A ',
        after: '. The popup has a field for the comment.',
        text: 'Good!',
        createdAt: '2026-12-05T20:00:00.000Z',
        ...overrides
      };
    }

    /** The comments of an item in the storage. */
    function stored(itemId: number): Comment[] {
      return JSON.parse(localStorage.getItem(`nazarick.comments.${itemId}`) ?? '[]') as Comment[];
    }

    /** The marks of the comments in the page: the id of the comment and the text of each mark. */
    function marks(screen: {container: HTMLElement}): (string | undefined)[][] {
      return [...screen.container.querySelectorAll<HTMLElement>('mark.comment')].map((mark) => [
        mark.dataset.commentId,
        mark.textContent
      ]);
    }

    /**
     * Starts the page with an item and a clipboard.
     *
     * @param item - The item of the page. Its id gives the URL.
     * @returns The screen and the function `writeText` of the clipboard.
     */
    async function startPage(item: ItemFull): Promise<{screen: RenderResult<typeof ItemPage>; writeText: ReturnType<typeof vi.fn>}> {
      const writeText = vi.fn().mockResolvedValue(undefined);
      Object.defineProperty(navigator, 'clipboard', {value: {writeText}, configurable: true});
      start(`/items/${item.id}`);
      api.item.mockResolvedValue(item);
      const screen = render(ItemPage, {context: appContext(app)});
      await settle(() => app.item.item !== null);
      return {screen, writeText};
    }

    /** Ends a selection with the pointer, then waits for the popup and its provisional highlight. */
    async function endSelection(element: Element, start: number, end: number): Promise<void> {
      selectText(element, start, end);
      await fireEvent.mouseUp(element);
      await settle(() => app.itemComments.pending !== null);
      await settle(() => document.querySelector('mark.comment.pending') !== null);
    }

    /** Writes a text in the first field of the popup and clicks `Save`, then waits for the provisional highlight to go. */
    async function savePopup(text: string): Promise<void> {
      const dialog = within(document.body).getByRole('dialog', {name: 'Comment'});
      await fireEvent.input(within(dialog).getAllByRole('textbox')[0]!, {target: {value: text}});
      await fireEvent.click(within(dialog).getByRole('button', {name: 'Save'}));
      await settle(() => document.querySelector('.comment-popup') === null);
      await settle(() => document.querySelector('mark.comment.pending') === null);
    }

    it('a selection in one block opens the popup; Save writes the storage and the text has a highlight', async () => {
      const {screen} = await startPage(makeItem({blocks: PAGE}));
      expect(screen.getByText('No comment')).toBeTruthy();
      const pre = screen.container.querySelector('pre.block-text')!;

      await endSelection(pre, 2, 13);

      // The browser selection is gone: the provisional highlight is the only mark.
      expect(window.getSelection()!.isCollapsed).toBe(true);
      expect(marks(screen)).toEqual([['pending', 'popup opens']]);
      const dialog = within(document.body).getByRole('dialog', {name: 'Comment'});
      expect(dialog.querySelector('blockquote')!.textContent).toBe('popup opens');
      expect((within(dialog).getByRole('button', {name: 'Save'}) as HTMLButtonElement).disabled).toBe(true);

      await savePopup('Good!');

      expect(stored(7)).toMatchObject([
        {
          itemId: 7,
          blockId: 'gscbg2l0',
          quote: 'popup opens',
          before: 'A ',
          // The context has 32 code units at most.
          after: '. The popup has a field for the ',
          text: 'Good!'
        }
      ]);
      expect(screen.getByText('1 comment')).toBeTruthy();
      expect(marks(screen)).toEqual([[stored(7)[0]!.id, 'popup opens']]);
      // The text of the block is the same.
      expect(pre.textContent).toBe(SENTENCE);
    });

    it('a selection in two blocks opens no popup; a selection with the keyboard opens it', async () => {
      const {screen} = await startPage(makeItem({blocks: PAGE}));
      const pres = screen.container.querySelectorAll('pre.block-text');
      const from = textRange(pres[0]!, 0, 2);
      const to = textRange(pres[1]!, 0, 5);
      const across = document.createRange();
      across.setStart(from.startContainer, from.startOffset);
      across.setEnd(to.endContainer, to.endOffset);
      window.getSelection()!.removeAllRanges();
      window.getSelection()!.addRange(across);
      await fireEvent.mouseUp(pres[1]!);

      expect(app.itemComments.pending).toBeNull();
      expect(document.querySelector('.comment-popup')).toBeNull();
      expect(marks(screen)).toEqual([]);

      // The end of a selection with the keyboard (shift and an arrow) is the event `keyup`.
      selectText(pres[1]!, 4, 10);
      await fireEvent.keyUp(pres[1]!);

      expect(app.itemComments.pending).toMatchObject({blockId: 'second', quote: 'second'});
    });

    it('a new opening of the page shows the highlights of the comments of the storage', async () => {
      localStorage.setItem(
        'nazarick.comments.8',
        JSON.stringify([comment({itemId: 8}), comment({id: 'c2', itemId: 8, blockId: 'second', quote: 'second block', before: 'The ', after: '.'})])
      );
      start('/items/7');
      api.item.mockImplementation((id) => Promise.resolve(makeItem({id: Number(id), blocks: PAGE})));
      const screen = render(ItemPage, {context: appContext(app)});
      await settle(() => app.item.item !== null);
      expect(marks(screen)).toEqual([]);

      app.item.open('8');
      await settle(() => app.item.item?.id === 8 && screen.container.querySelectorAll('mark.comment').length === 2);

      expect(marks(screen)).toEqual([
        ['c1', 'popup opens'],
        ['c2', 'second block']
      ]);
      expect(screen.getByText('2 comments')).toBeTruthy();
    });

    it('a click on a highlight opens the popup; Save changes the comment; Remove removes this comment only', async () => {
      localStorage.setItem(
        'nazarick.comments.7',
        JSON.stringify([comment(), comment({id: 'c2', blockId: 'second', quote: 'second block', before: 'The ', after: '.'})])
      );
      const {screen} = await startPage(makeItem({blocks: PAGE}));
      await settle(() => screen.container.querySelectorAll('mark.comment').length === 2);
      const first = screen.container.querySelector('mark.comment[data-comment-id="c1"]')!;

      await fireEvent.click(first);
      // The highlights are new elements after the change of the popup.
      await settle(() => screen.container.querySelector('mark.comment.active') !== null);

      const dialog = within(document.body).getByRole('dialog', {name: 'Comment'});
      expect(dialog.querySelector('blockquote')!.textContent).toBe('popup opens');
      expect((within(dialog).getByRole('textbox', {name: 'Comment 1'}) as HTMLTextAreaElement).value).toBe('Good!');
      // The highlight of the popup has the class `active`; the other has it not.
      expect([...screen.container.querySelectorAll('mark.comment')].map((mark) => mark.classList.contains('active'))).toEqual([true, false]);

      await savePopup('Better!');

      expect(stored(7).map((entry) => entry.text)).toEqual(['Better!', 'Good!']);
      // The click on the highlight did not start a new comment.
      expect(app.itemComments.pending).toBeNull();

      await fireEvent.click(screen.container.querySelector('mark.comment[data-comment-id="c2"]')!);
      await settle(() => document.querySelector('.comment-popup') !== null);
      const again = within(document.body).getByRole('dialog', {name: 'Comment'});
      await fireEvent.click(within(again).getByRole('button', {name: 'Remove'}));
      await settle(() => app.itemComments.count === 1);

      expect(stored(7).map((entry) => entry.id)).toEqual(['c1']);
      expect(marks(screen)).toEqual([['c1', 'popup opens']]);
      expect(screen.container.querySelector('#block-gscbg2l0 pre')!.textContent).toBe(SENTENCE);
    });

    it('Copy comments writes the text of the example of the todo', async () => {
      localStorage.setItem(
        'nazarick.comments.18',
        JSON.stringify([comment({itemId: 18, quote: SENTENCE.slice(0, -1), before: '', after: '.'})])
      );
      const {screen, writeText} = await startPage(
        makeItem({id: 18, slug: 'todo-web-text-comments', blocks: PAGE})
      );
      await settle(() => screen.container.querySelectorAll('mark.comment').length === 1);

      await fireEvent.click(screen.getByRole('button', {name: 'Copy comments'}));
      await settle(() => screen.queryByRole('button', {name: 'Copy comments'}) === null);

      expect(writeText).toHaveBeenCalledTimes(1);
      expect(writeText).toHaveBeenCalledWith(
        'Item #18 (todo-web-text-comments), block gscbg2l0:\n> A popup opens. The popup has a field for the comment\n\nGood!\n'
      );
    });

    it('Remove all comments needs Yes, and keeps the comments of another item', async () => {
      localStorage.setItem('nazarick.comments.8', JSON.stringify([comment({itemId: 8})]));
      localStorage.setItem('nazarick.comments.7', JSON.stringify([comment(), comment({id: 'c2', blockId: 'second', quote: 'second block', before: 'The ', after: '.'})]));
      const {screen} = await startPage(makeItem({blocks: PAGE}));
      await settle(() => screen.container.querySelectorAll('mark.comment').length === 2);

      await fireEvent.click(screen.getByRole('button', {name: 'Remove all comments'}));
      expect(screen.getByText('Remove the 2 comments of this page?')).toBeTruthy();
      await fireEvent.click(screen.getByRole('button', {name: 'No'}));
      expect(app.itemComments.count).toBe(2);

      await fireEvent.click(screen.getByRole('button', {name: 'Remove all comments'}));
      await fireEvent.click(screen.getByRole('button', {name: 'Yes'}));
      await settle(() => screen.container.querySelectorAll('mark.comment').length === 0);

      expect(screen.getByText('No comment')).toBeTruthy();
      expect(localStorage.getItem('nazarick.comments.7')).toBeNull();
      expect(stored(8)).toHaveLength(1);
    });

    it('a comment on a text that is not in the page is an orphan; Remove removes one, Remove orphans removes all', async () => {
      localStorage.setItem(
        'nazarick.comments.7',
        JSON.stringify([comment({quote: 'A popup closes.'}), comment({id: 'c2', quote: 'Gone too.'}), comment({id: 'c3', blockId: 'no-such-block'})])
      );
      const {screen, writeText} = await startPage(makeItem({blocks: PAGE}));
      await settle(() => screen.container.querySelectorAll('.orphan-list li').length === 3);
      const list = within(screen.container.querySelector('.orphan-list')!);

      expect(list.getByRole('heading', {name: 'Orphan comments'})).toBeTruthy();
      // Two orphans are on the same block, and one is on a block that is not in the page.
      expect(within(screen.container).getAllByText('Item #7 (memory-index), block gscbg2l0: (orphan)')).toHaveLength(2);
      expect(within(screen.container).getByText('Item #7 (memory-index), block no-such-block: (orphan)')).toBeTruthy();
      expect(list.getByText('A popup closes.').tagName).toBe('BLOCKQUOTE');
      expect(marks(screen)).toEqual([]);

      await fireEvent.click(screen.getByRole('button', {name: 'Copy orphans'}));
      expect(writeText).toHaveBeenLastCalledWith(
        'Item #7 (memory-index), block gscbg2l0: (orphan)\n> A popup closes.\n\nGood!\n\nItem #7 (memory-index), block gscbg2l0: (orphan)\n> Gone too.\n\nGood!\n\nItem #7 (memory-index), block no-such-block: (orphan)\n> popup opens\n\nGood!\n'
      );

      await fireEvent.click(screen.container.querySelectorAll('.orphan-list li button')[0]!);
      await settle(() => app.itemComments.count === 2);

      expect(stored(7).map((entry) => entry.id)).toEqual(['c2', 'c3']);
      await fireEvent.click(screen.getByRole('button', {name: 'Remove orphans'}));
      await settle(() => app.itemComments.count === 0 && screen.container.querySelector('.orphan-list') === null);

      expect(localStorage.getItem('nazarick.comments.7')).toBeNull();
    });

    it('the same comment is a highlight in the three forms of the page; in the rendered form a selection in a cell gives the row', async () => {
      const {screen, writeText} = await startPage(makeItem({blocks: TABLE}));

      // The view by blocks.
      await endSelection(screen.container.querySelector('pre.block-text')!, 2, 13);
      await savePopup('Good!');
      const first = stored(7)[0]!.id;
      expect(marks(screen)).toEqual([[first, 'popup opens']]);

      // The whole page as text: the highlight is in the block of the text, and the text is the same.
      app.item.setView('page');
      await settle(() => app.item.view === 'page');
      await settle(() => screen.container.querySelector('span.page-block mark.comment') !== null);
      expect(marks(screen)).toEqual([[first, 'popup opens']]);
      expect(screen.container.querySelector('pre.page-text')!.textContent).toBe(`${SENTENCE}\n\n| A | B |\n|---|---|\n| One | Two |`);

      // The whole page as rendered.
      app.item.setRender('html');
      await settle(() => app.item.render === 'html');
      await settle(() => screen.container.querySelector('div.markdown mark.comment') !== null);
      expect(screen.container.querySelector('p[data-block-ids="gscbg2l0"] mark.comment')!.textContent).toBe('popup opens');

      // A selection in one cell of the table: the block is the row.
      const cell = screen.container.querySelector('tr[data-block-ids="row1"] td')!;
      await endSelection(cell, 1, 3);
      expect(app.itemComments.pending).toMatchObject({blockId: 'row1', quote: 'ne'});
      await savePopup('In the cell.');
      expect(marks(screen)).toEqual([
        [first, 'popup opens'],
        [stored(7)[1]!.id, 'ne']
      ]);

      await fireEvent.click(screen.getByRole('button', {name: 'Copy comments'}));

      // The copy is in the order of the page: the paragraph, then the row.
      expect(writeText).toHaveBeenLastCalledWith(
        [
          'Item #7 (memory-index), block gscbg2l0:',
          '> popup opens',
          '',
          'Good!',
          '',
          'Item #7 (memory-index), block row1:',
          '> ne',
          '',
          'In the cell.',
          ''
        ].join('\n')
      );
    });

    it('a new version of the item removes the marks of the old page, and the comment becomes an orphan', async () => {
      localStorage.setItem('nazarick.comments.7', JSON.stringify([comment(), comment({id: 'c2', blockId: 'second', quote: 'second block', before: 'The ', after: '.'})]));
      const {screen} = await startPage(makeItem({blocks: PAGE}));
      await settle(() => screen.container.querySelectorAll('mark.comment').length === 2);

      // The page of another item, then the page of the item 7 at a new version: the first
      // block changed.
      api.item.mockImplementation((id) =>
        Promise.resolve(
          Number(id) === 8
            ? makeItem({id: 8})
            : makeItem({
                version: 4,
                blocks: [makeBlock({id: 'gscbg2l0', markdown: 'Other text now.'}), PAGE[1]!]
              })
        )
      );
      app.item.open('8');
      await settle(() => app.item.item?.id === 8);
      app.item.open('7');
      await settle(() => app.item.item?.version === 4 && screen.container.querySelector('#block-gscbg2l0 pre')?.textContent === 'Other text now.');

      // No mark and no text of the old page stays. The comment of the block that did not
      // change is still a highlight.
      expect(marks(screen)).toEqual([['c2', 'second block']]);
      expect(screen.container.querySelector('#block-gscbg2l0')!.querySelector('mark')).toBeNull();
      expect(screen.container.querySelector('.page-content')!.textContent).not.toContain('popup opens');
      // The first comment is an orphan now.
      await settle(() => screen.container.querySelectorAll('.orphan-list li').length === 1);
      expect(within(screen.container.querySelector('.orphan-list')!).getByText('popup opens').tagName).toBe('BLOCKQUOTE');
    });
  });
});
