import {describe, it, expect, afterEach, vi} from 'vitest';
import {fireEvent, render, within} from '@testing-library/svelte';

import MermaidDiagram from './MermaidDiagram.svelte';
import {appContext, endTestApp, settle, startTestApp} from './componentTestHelpers.js';
import {falseMermaid} from '../mermaid/falseMermaid.js';
import {deferred} from '../../stores/testHelpers.js';
import type {AppStore} from '../../stores/AppStore.js';

describe('MermaidDiagram', () => {
  const FLOWCHART = 'flowchart LR\n    A --> B';
  const MARKDOWN = `\`\`\`mermaid\n${FLOWCHART}\n\`\`\`\n`;
  const SVG = '<svg data-mermaid="graph"></svg>';

  let app: AppStore;

  /** What the tests read on the page that `render` gives. */
  interface Screen {
    container: HTMLElement;
    getByRole: (role: string, options?: {name?: string}) => HTMLElement;
    rerender: (props: Record<string, unknown>) => Promise<void>;
  }

  /** Renders the box of a diagram, on the page `/items/7`. */
  function renderDiagram(props: Partial<Record<string, unknown>> = {}): Screen {
    return render(MermaidDiagram, {
      props: {blockId: 'graph', source: FLOWCHART, markdown: MARKDOWN, ...props},
      context: appContext(app)
    }) as unknown as Screen;
  }

  afterEach(() => {
    endTestApp(app);
    localStorage.clear();
    vi.restoreAllMocks();
  });

  /** The `details` of the source of the diagram in the page. */
  function detailsOf(screen: Screen): HTMLDetailsElement {
    return screen.container.querySelector('details.mermaid-source') as HTMLDetailsElement;
  }

  it('shows the source by default, and does not call Mermaid', async () => {
    ({app} = startTestApp('/items/7'));

    const screen = renderDiagram();

    expect(screen.container.querySelector('pre.mermaid-source')!.textContent).toBe(MARKDOWN);
    expect(screen.container.querySelector('svg')).toBeNull();
    expect(falseMermaid.render).not.toHaveBeenCalled();
    // The toggle of the diagram says that the source is on.
    const toggle = screen.getByRole('group', {name: 'Diagram graph'});
    expect(toggle.querySelector('[aria-pressed="true"]')!.textContent!.trim()).toBe('Source');
  });

  it('shows the SVG, with the source collapsed under it, when the page asks for the diagrams', async () => {
    ({app} = startTestApp('/items/7'));
    falseMermaid.render.mockResolvedValue({svg: SVG});
    const screen = renderDiagram();

    app.item.setDiagrams('rendered');

    await settle(() => screen.container.querySelector('svg[data-mermaid="graph"]') !== null);
    expect(falseMermaid.render).toHaveBeenCalledTimes(1);
    expect(falseMermaid.render.mock.calls[0]![1]).toBe(FLOWCHART);
    const details = detailsOf(screen);
    expect(details.open).toBe(false);
    expect(details.querySelector('pre')!.textContent).toBe(MARKDOWN);
    expect(screen.getByRole('group', {name: 'Diagram graph'}).querySelector('[aria-pressed="true"]')!.textContent!.trim()).toBe(
      'Rendered'
    );
  });

  it('says that it renders while Mermaid works', async () => {
    ({app} = startTestApp('/items/7'));
    const answer = deferred<{svg: string}>();
    falseMermaid.render.mockImplementation(() => answer.promise);
    const screen = renderDiagram();

    app.item.setDiagrams('rendered');
    await settle(() => screen.container.querySelector('.mermaid-loading') !== null);
    expect(screen.container.querySelector('.mermaid-loading')!.textContent).toBe('Rendering the diagram...');
    expect(screen.container.querySelector('svg')).toBeNull();

    answer.resolve({svg: SVG});
    await settle(() => screen.container.querySelector('svg[data-mermaid="graph"]') !== null);
    expect(screen.container.querySelector('.mermaid-loading')).toBeNull();
  });

  it('shows the error and the source when Mermaid refuses the text', async () => {
    ({app} = startTestApp('/items/7'));
    falseMermaid.render.mockRejectedValue(new Error('Parse error on line 2'));
    const screen = renderDiagram();

    app.item.setDiagrams('rendered');

    await settle(() => screen.container.querySelector('[role="alert"]') !== null);
    expect(screen.getByRole('alert').textContent).toBe('The diagram has an error: Parse error on line 2');
    expect(screen.container.querySelector('pre.mermaid-source')!.textContent).toBe(MARKDOWN);
    expect(screen.container.querySelector('svg')).toBeNull();
  });

  it('gives the message of a rejection that is not an Error', async () => {
    ({app} = startTestApp('/items/7'));
    falseMermaid.render.mockRejectedValue('no diagram type');
    const screen = renderDiagram();

    app.item.setDiagrams('rendered');

    await settle(() => screen.container.querySelector('[role="alert"]') !== null);
    expect(screen.getByRole('alert').textContent).toBe('The diagram has an error: no diagram type');
  });

  it('follows the toggle of the page: the source again when the page is `Source`', async () => {
    ({app} = startTestApp('/items/7'));
    falseMermaid.render.mockResolvedValue({svg: SVG});
    const screen = renderDiagram();

    app.item.setDiagrams('rendered');
    await settle(() => screen.container.querySelector('svg[data-mermaid="graph"]') !== null);

    app.item.setDiagrams('source');
    await settle(() => screen.container.querySelector('svg') === null);

    expect(screen.container.querySelector('pre.mermaid-source')!.textContent).toBe(MARKDOWN);
  });

  it('the toggle of the diagram changes this diagram only, without the URL or the storage', async () => {
    ({app} = startTestApp('/items/7'));
    falseMermaid.render.mockResolvedValue({svg: SVG});
    const screen = renderDiagram();
    const toggle = within(screen.getByRole('group', {name: 'Diagram graph'}));

    await fireEvent.click(toggle.getByRole('button', {name: 'Rendered'}));
    await settle(() => screen.container.querySelector('svg[data-mermaid="graph"]') !== null);
    expect(app.itemRoute.data).toEqual({id: '7', hash: ''});
    expect(window.location.search).toBe('');
    expect(localStorage.getItem('nazarick.diagrams')).toBeNull();

    await fireEvent.click(toggle.getByRole('button', {name: 'Source'}));
    await settle(() => screen.container.querySelector('svg') === null);
    expect(screen.container.querySelector('pre.mermaid-source')!.textContent).toBe(MARKDOWN);
    expect(falseMermaid.render).toHaveBeenCalledTimes(1);
  });

  it('drops the answer of a render that is not the last: a new source, then the old answer', async () => {
    ({app} = startTestApp('/items/7'));
    const first = deferred<{svg: string}>();
    const second = deferred<{svg: string}>();
    falseMermaid.render
      .mockImplementationOnce(() => first.promise)
      .mockImplementationOnce(() => second.promise);
    const screen = renderDiagram();

    app.item.setDiagrams('rendered');
    await settle(() => falseMermaid.render.mock.calls.length === 1);
    // The source changes: the first render is not the last.
    await screen.rerender({source: 'graph TD\n  A'});
    await settle(() => falseMermaid.render.mock.calls.length === 2);

    second.resolve({svg: SVG});
    await settle(() => screen.container.querySelector('svg[data-mermaid="graph"]') !== null);
    first.resolve({svg: '<svg data-mermaid="old"></svg>'});
    await new Promise((resolve) => setTimeout(resolve, 0));

    expect(screen.container.querySelector('svg')!.getAttribute('data-mermaid')).toBe('graph');
    expect(falseMermaid.render.mock.calls.map((call) => call[1])).toEqual([FLOWCHART, 'graph TD\n  A']);
  });

  it('marks a phantom block with its gate', async () => {
    ({app} = startTestApp('/items/7'));
    const screen = renderDiagram({phantom: true, gate: 'g1'});

    const box = screen.container.querySelector('.mermaid')!;
    expect(box.classList.contains('phantom')).toBe(true);
    expect(box.querySelector('.gate')!.textContent).toBe('gate: g1');
  });

  it('gives the button Full screen with the diagram only', async () => {
    ({app} = startTestApp('/items/7'));
    falseMermaid.render.mockResolvedValue({svg: SVG});
    const screen = renderDiagram();

    // The source: no button.
    expect(within(screen.container).queryByRole('button', {name: 'Full screen'})).toBeNull();

    app.item.setDiagrams('rendered');
    await settle(() => screen.container.querySelector('svg[data-mermaid="graph"]') !== null);

    expect(within(screen.container).getByRole('button', {name: 'Full screen'})).toBeTruthy();
  });

  it('opens the popup with Full screen, and closes it with its button Close', async () => {
    ({app} = startTestApp('/items/7'));
    falseMermaid.render.mockResolvedValue({svg: SVG});
    const screen = renderDiagram();
    app.item.setDiagrams('rendered');
    await settle(() => screen.container.querySelector('svg[data-mermaid="graph"]') !== null);

    await fireEvent.click(within(screen.container).getByRole('button', {name: 'Full screen'}));

    // The popup is a dialog with the name of the diagram. Mermaid renders a second time.
    const popup = within(document.body).getByRole('dialog', {name: 'Diagram graph'});
    expect(popup).toBeTruthy();
    expect(falseMermaid.render).toHaveBeenCalledTimes(2);
    expect(document.body.style.overflow).toBe('hidden');

    await fireEvent.click(within(popup).getByRole('button', {name: 'Close'}));
    await settle(() => document.querySelector('[role="dialog"]') === null);

    expect(document.querySelector('[role="dialog"]')).toBeNull();
    expect(document.body.style.overflow).toBe('');
  });

  it('gives no button Full screen when Mermaid refuses the text', async () => {
    ({app} = startTestApp('/items/7'));
    falseMermaid.render.mockRejectedValue(new Error('Parse error on line 2'));
    const screen = renderDiagram();

    app.item.setDiagrams('rendered');
    await settle(() => screen.container.querySelector('[role="alert"]') !== null);

    expect(within(screen.container).queryByRole('button', {name: 'Full screen'})).toBeNull();
  });
});
