import {describe, it, expect, afterEach, vi} from 'vitest';
import {fireEvent, render} from '@testing-library/svelte';

import MermaidPopup from './MermaidPopup.svelte';
import {appContext, endTestApp, settle, startTestApp} from './componentTestHelpers.js';
import {falseMermaid} from '../mermaid/falseMermaid.js';
import {deferred} from '../../stores/testHelpers.js';
import type {AppStore} from '../../stores/AppStore.js';

describe('MermaidPopup', () => {
  const FLOWCHART = 'flowchart LR\n    A --> B';
  const START = 'translate(0px, 0px) scale(1)';

  let app: AppStore;

  /** What the tests read on the page that `render` gives. */
  interface Screen {
    container: HTMLElement;
    getByRole: (role: string, options?: {name?: string}) => HTMLElement;
    getByText: (text: string) => HTMLElement;
    rerender: (props: Record<string, unknown>) => Promise<void>;
  }

  /** Renders the popup with a false `onclose`. */
  function renderPopup(): {screen: Screen; onclose: ReturnType<typeof vi.fn>} {
    const onclose = vi.fn();
    const screen = render(MermaidPopup, {
      props: {source: FLOWCHART, blockId: 'graph', onclose},
      context: appContext(app)
    }) as unknown as Screen;
    return {screen, onclose};
  }

  function stageOf(screen: Screen): HTMLElement {
    return screen.container.querySelector('.mermaid-popup-stage') as HTMLElement;
  }

  function viewportOf(screen: Screen): HTMLElement {
    return screen.container.querySelector('.mermaid-popup-viewport') as HTMLElement;
  }

  /** Waits for the diagram, then gives the popup. */
  async function openPopup(): Promise<{screen: Screen; onclose: ReturnType<typeof vi.fn>}> {
    const popup = renderPopup();
    await settle(() => stageOf(popup.screen) !== null);
    return popup;
  }

  /** Sends an event of the wheel to the viewport. The event must be cancelled by the popup. */
  function wheel(screen: Screen, deltaY: number, clientX = 0, clientY = 0): void {
    const event = new WheelEvent('wheel', {deltaY, clientX, clientY, deltaMode: 0, bubbles: true, cancelable: true});
    viewportOf(screen).dispatchEvent(event);
    expect(event.defaultPrevented).toBe(true);
  }

  /** Reads the transform of the stage: `x`, `y` and the scale. */
  function viewOf(screen: Screen): {x: number; y: number; scale: number} {
    const parts = stageOf(screen).style.transform.match(/translate\(([^,]+)px, ([^)]+)px\) scale\(([^)]+)\)/)!;
    return {x: Number(parts[1]), y: Number(parts[2]), scale: Number(parts[3])};
  }

  /**
   * Sends an event of the pointer to an element.
   *
   * jsdom has no `PointerEvent`: the event is a `MouseEvent`, with the position, and the
   * `pointerId` is on the event by hand.
   */
  async function pointerEvent(
    target: Element,
    type: string,
    init: {pointerId: number; clientX: number; clientY: number}
  ): Promise<void> {
    const event = new MouseEvent(type, {...init, bubbles: true, cancelable: true});
    Object.defineProperty(event, 'pointerId', {value: init.pointerId});
    await fireEvent(target, event);
  }

  afterEach(() => {
    endTestApp(app);
    vi.restoreAllMocks();
  });

  it('is a dialog with the name of the diagram, and renders the diagram a second time', async () => {
    ({app} = startTestApp('/items/7'));
    const {screen} = renderPopup();

    const dialog = screen.getByRole('dialog', {name: 'Diagram graph'});
    expect(dialog.classList.contains('mermaid-popup')).toBe(true);
    expect(dialog.getAttribute('aria-modal')).toBe('true');
    // The diagram is not there before the answer of Mermaid.
    expect(stageOf(screen)).toBeNull();

    await settle(() => stageOf(screen) !== null);

    expect(falseMermaid.render).toHaveBeenCalledTimes(1);
    expect(falseMermaid.render.mock.calls[0]![1]).toBe(FLOWCHART);
    expect(screen.container.querySelector('svg[data-mermaid="false"]')).toBeTruthy();
    expect(screen.getByText('100%')).toBeTruthy();
    // The page does not scroll behind the popup.
    expect(document.body.style.overflow).toBe('hidden');
  });

  it('puts the scroll of the page back when the popup goes', async () => {
    ({app} = startTestApp('/items/7'));
    document.body.style.overflow = 'auto';
    const {screen} = renderPopup();
    await settle(() => stageOf(screen) !== null);
    expect(document.body.style.overflow).toBe('hidden');

    endTestApp(app);

    expect(document.body.style.overflow).toBe('auto');
    ({app} = startTestApp('/items/7'));
  });

  it('zooms in with the wheel up, and shows the scale', async () => {
    ({app} = startTestApp('/items/7'));
    const {screen} = await openPopup();

    wheel(screen, -200);
    await settle(() => viewOf(screen).scale > 1);

    const {x, y, scale} = viewOf(screen);
    // The viewport of jsdom has no size: the pointer is at the center of the viewport.
    expect(scale).toBeGreaterThan(1);
    expect(x).toBe(0);
    expect(y).toBe(0);
    expect(screen.getByText(`${Math.round(scale * 100)}%`)).toBeTruthy();
  });

  it('zooms out with the wheel down, and does not go below the smallest scale', async () => {
    ({app} = startTestApp('/items/7'));
    const {screen} = await openPopup();

    wheel(screen, 200);
    await settle(() => viewOf(screen).scale < 1);
    expect(viewOf(screen).scale).toBeLessThan(1);

    wheel(screen, 10000);
    await settle(() => viewOf(screen).scale === 0.1);
    expect(screen.getByText('10%')).toBeTruthy();
  });

  it('zooms around the pointer: the point of the pointer stays where it is', async () => {
    ({app} = startTestApp('/items/7'));
    const {screen} = await openPopup();

    wheel(screen, -200, 150, -40);
    await settle(() => viewOf(screen).scale > 1);

    const {x, y, scale} = viewOf(screen);
    expect(x + 150 * scale).toBeCloseTo(150);
    expect(y - 40 * scale).toBeCloseTo(-40);
  });

  it('moves the diagram with a drag that starts on the empty area, in steps', async () => {
    ({app} = startTestApp('/items/7'));
    const {screen, onclose} = await openPopup();
    const viewport = viewportOf(screen);

    await pointerEvent(viewport, 'pointerdown', {pointerId: 7, clientX: 100, clientY: 50});
    await pointerEvent(viewport, 'pointermove', {pointerId: 7, clientX: 130, clientY: 40});
    await settle(() => stageOf(screen).style.transform === 'translate(30px, -10px) scale(1)');

    // The second move adds its own step.
    await pointerEvent(viewport, 'pointermove', {pointerId: 7, clientX: 125, clientY: 60});
    await settle(() => stageOf(screen).style.transform === 'translate(25px, 10px) scale(1)');

    // The drag ended: a move changes nothing, and a drag is not a click.
    await pointerEvent(viewport, 'pointerup', {pointerId: 7, clientX: 125, clientY: 60});
    await pointerEvent(viewport, 'pointermove', {pointerId: 7, clientX: 400, clientY: 400});
    expect(stageOf(screen).style.transform).toBe('translate(25px, 10px) scale(1)');
    expect(onclose).not.toHaveBeenCalled();
  });

  it('ignores the move of another pointer during a drag', async () => {
    ({app} = startTestApp('/items/7'));
    const {screen} = await openPopup();
    const viewport = viewportOf(screen);

    await pointerEvent(viewport, 'pointerdown', {pointerId: 7, clientX: 100, clientY: 50});
    await pointerEvent(viewport, 'pointermove', {pointerId: 8, clientX: 300, clientY: 200});
    await settle(() => true);

    expect(stageOf(screen).style.transform).toBe(START);
  });

  it('does not move the diagram for a drag that starts on the diagram: its text stays selectable', async () => {
    ({app} = startTestApp('/items/7'));
    const {screen} = await openPopup();
    const stage = stageOf(screen);

    await pointerEvent(stage, 'pointerdown', {pointerId: 7, clientX: 100, clientY: 50});
    await pointerEvent(stage, 'pointermove', {pointerId: 7, clientX: 300, clientY: 200});
    await pointerEvent(stage, 'pointerup', {pointerId: 7, clientX: 300, clientY: 200});
    await settle(() => true);

    expect(stage.style.transform).toBe(START);
    expect(stage.classList.contains('mermaid-popup-stage')).toBe(true);
  });

  it('closes on a click on the empty area, on Escape, and on the button Close', async () => {
    ({app} = startTestApp('/items/7'));
    const {screen, onclose} = await openPopup();
    const viewport = viewportOf(screen);

    await pointerEvent(viewport, 'pointerdown', {pointerId: 7, clientX: 10, clientY: 10});
    await pointerEvent(viewport, 'pointerup', {pointerId: 7, clientX: 10, clientY: 10});
    expect(onclose).toHaveBeenCalledTimes(1);

    await fireEvent.keyDown(window, {key: 'Escape'});
    expect(onclose).toHaveBeenCalledTimes(2);

    // Another key does nothing.
    await fireEvent.keyDown(window, {key: 'Enter'});
    expect(onclose).toHaveBeenCalledTimes(2);

    await fireEvent.click(screen.getByRole('button', {name: 'Close'}));
    expect(onclose).toHaveBeenCalledTimes(3);
  });

  it('closes for a move of less than 4 pixels, and not for a drag', async () => {
    ({app} = startTestApp('/items/7'));
    const {screen, onclose} = await openPopup();
    const viewport = viewportOf(screen);

    // 3 pixels: a click.
    await pointerEvent(viewport, 'pointerdown', {pointerId: 7, clientX: 10, clientY: 10});
    await pointerEvent(viewport, 'pointermove', {pointerId: 7, clientX: 13, clientY: 10});
    await pointerEvent(viewport, 'pointerup', {pointerId: 7, clientX: 13, clientY: 10});
    expect(onclose).toHaveBeenCalledTimes(1);

    // 5 pixels: a drag. The 3 pixels of the click moved the stage too.
    await pointerEvent(viewport, 'pointerdown', {pointerId: 7, clientX: 10, clientY: 10});
    await pointerEvent(viewport, 'pointermove', {pointerId: 7, clientX: 15, clientY: 10});
    await pointerEvent(viewport, 'pointerup', {pointerId: 7, clientX: 15, clientY: 10});
    await settle(() => stageOf(screen).style.transform === 'translate(8px, 0px) scale(1)');
    expect(onclose).toHaveBeenCalledTimes(1);
  });

  it('ends a drag that the browser cancels: nothing moves and nothing closes', async () => {
    ({app} = startTestApp('/items/7'));
    const {screen, onclose} = await openPopup();
    const viewport = viewportOf(screen);

    await pointerEvent(viewport, 'pointerdown', {pointerId: 7, clientX: 10, clientY: 10});
    await fireEvent.pointerCancel(viewport, {pointerId: 7, bubbles: true});
    await pointerEvent(viewport, 'pointermove', {pointerId: 7, clientX: 90, clientY: 90});
    await pointerEvent(viewport, 'pointerup', {pointerId: 7, clientX: 90, clientY: 90});
    await settle(() => true);

    expect(stageOf(screen).style.transform).toBe(START);
    expect(onclose).not.toHaveBeenCalled();
  });

  it('puts the view back at its start with Reset view', async () => {
    ({app} = startTestApp('/items/7'));
    const {screen} = await openPopup();
    const viewport = viewportOf(screen);

    await pointerEvent(viewport, 'pointerdown', {pointerId: 7, clientX: 0, clientY: 0});
    await pointerEvent(viewport, 'pointermove', {pointerId: 7, clientX: 20, clientY: 30});
    await pointerEvent(viewport, 'pointerup', {pointerId: 7, clientX: 20, clientY: 30});
    wheel(screen, -300);
    await settle(() => stageOf(screen).style.transform !== START && viewOf(screen).scale > 1);

    await fireEvent.click(screen.getByRole('button', {name: 'Reset view'}));
    await settle(() => stageOf(screen).style.transform === START);

    expect(screen.getByText('100%')).toBeTruthy();
  });

  it('shows the error of Mermaid in place of the diagram', async () => {
    ({app} = startTestApp('/items/7'));
    falseMermaid.render.mockRejectedValue(new Error('Parse error on line 2'));
    const {screen} = renderPopup();

    await settle(() => screen.container.querySelector('[role="alert"]') !== null);

    expect(screen.getByRole('alert').textContent).toBe('The diagram has an error: Parse error on line 2');
    expect(stageOf(screen)).toBeNull();
    expect(screen.container.querySelector('button[disabled]')).toBeNull();
  });

  it('drops the answer of a render that is not the last: a new source, then the old answer', async () => {
    ({app} = startTestApp('/items/7'));
    const first = deferred<{svg: string}>();
    const second = deferred<{svg: string}>();
    falseMermaid.render
      .mockImplementationOnce(() => first.promise)
      .mockImplementationOnce(() => second.promise);
    const {screen} = renderPopup();
    await settle(() => falseMermaid.render.mock.calls.length === 1);

    await screen.rerender({source: 'graph TD\n  A'});
    await settle(() => falseMermaid.render.mock.calls.length === 2);

    second.resolve({svg: '<svg data-mermaid="second"></svg>'});
    await settle(() => screen.container.querySelector('svg[data-mermaid="second"]') !== null);
    first.resolve({svg: '<svg data-mermaid="first"></svg>'});
    await settle(() => true);

    expect(screen.container.querySelector('svg[data-mermaid="first"]')).toBeNull();
    expect(screen.container.querySelector('svg[data-mermaid="second"]')).toBeTruthy();
  });
});
