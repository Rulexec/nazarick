import {describe, it, expect, afterEach, vi} from 'vitest';
import {cleanup, render} from '@testing-library/svelte';

import CopyId from './CopyId.svelte';
import {clickEvent, settle} from './componentTestHelpers.js';

describe('CopyId', () => {
  afterEach(() => {
    cleanup();
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  /** Gives the clipboard of the browser to the test. `writeText` is the function of the copy. */
  function clipboard(writeText: ReturnType<typeof vi.fn> | undefined): void {
    Object.defineProperty(navigator, 'clipboard', {
      value: writeText === undefined ? undefined : {writeText},
      configurable: true
    });
  }

  it('shows the id in the header and copies its reference', async () => {
    vi.useFakeTimers();
    const writeText = vi.fn().mockResolvedValue(undefined);
    clipboard(writeText);
    const screen = render(CopyId, {props: {id: 24, showId: true}});
    await settle(() => true);

    // The button shows the digits. The name of the button is its content, thus the test
    // finds it by its title.
    const button = screen.getByTitle('Copy #24');
    expect(button.tagName).toBe('BUTTON');
    expect(button.textContent?.trim()).toBe('24');

    clickEvent(button);
    await settle(() => true);

    expect(writeText).toHaveBeenCalledTimes(1);
    expect(writeText).toHaveBeenCalledWith('#24');
    expect(screen.getByRole('button', {name: 'Copied'}).textContent?.trim()).toBe('Copied');

    // After 2000 ms the button shows the digits again.
    vi.advanceTimersByTime(2000);
    await settle(() => true);
    expect(screen.queryByRole('button', {name: 'Copied'})).toBeNull();
    expect(screen.getByTitle('Copy #24').textContent?.trim()).toBe('24');
  });

  it('shows an icon with no text beside an id and copies its reference', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    clipboard(writeText);
    const screen = render(CopyId, {props: {id: 24}});
    await settle(() => true);

    // The name of the button comes from its title: the icon has no name.
    const button = screen.getByRole('button', {name: 'Copy #24'});
    expect(button.textContent).toBe('');
    expect(button.querySelectorAll('svg[aria-hidden="true"]')).toHaveLength(1);

    clickEvent(button);
    await settle(() => true);

    expect(writeText).toHaveBeenCalledWith('#24');
    expect(screen.getByRole('button', {name: 'Copied'}).textContent?.trim()).toBe('Copied');
  });

  it('is disabled when the clipboard is not available', async () => {
    clipboard(undefined);
    const screen = render(CopyId, {props: {id: 24, showId: true}});
    await settle(() => true);

    expect((screen.getByTitle('Copy #24') as HTMLButtonElement).disabled).toBe(true);
    expect(screen.getByTitle('Copy #24').textContent?.trim()).toBe('24');
  });

  it('shows nothing when the browser refuses the copy', async () => {
    const writeText = vi.fn().mockRejectedValue(new Error('The user refused.'));
    clipboard(writeText);
    const screen = render(CopyId, {props: {id: 24, showId: true}});
    await settle(() => true);

    clickEvent(screen.getByTitle('Copy #24'));
    await settle(() => true);

    expect(writeText).toHaveBeenCalledTimes(1);
    expect(screen.getByTitle('Copy #24').textContent?.trim()).toBe('24');
    expect(screen.queryByRole('button', {name: 'Copied'})).toBeNull();
  });

  it('a new id ends the message Copied', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    clipboard(writeText);
    const screen = render(CopyId, {props: {id: 24, showId: true}});
    await settle(() => true);

    clickEvent(screen.getByTitle('Copy #24'));
    await settle(() => screen.queryByRole('button', {name: 'Copied'}) !== null);

    await screen.rerender({id: 25, showId: true});
    await settle(() => true);

    expect(screen.queryByRole('button', {name: 'Copied'})).toBeNull();
    expect(screen.getByTitle('Copy #25').textContent?.trim()).toBe('25');
  });

  it('a second copy restarts the timer of the message', async () => {
    vi.useFakeTimers();
    const writeText = vi.fn().mockResolvedValue(undefined);
    clipboard(writeText);
    const screen = render(CopyId, {props: {id: 24, showId: true}});
    await settle(() => true);

    clickEvent(screen.getByTitle('Copy #24'));
    await settle(() => true);
    vi.advanceTimersByTime(1500);
    clickEvent(screen.getByRole('button', {name: 'Copied'}));
    await settle(() => true);
    expect(writeText).toHaveBeenCalledTimes(2);

    // The first timer would end the message at 2000 ms. The second copy started a new one.
    vi.advanceTimersByTime(500);
    await settle(() => true);
    expect(screen.queryByRole('button', {name: 'Copied'})).not.toBeNull();

    vi.advanceTimersByTime(1500);
    await settle(() => true);
    expect(screen.queryByRole('button', {name: 'Copied'})).toBeNull();
  });
});
