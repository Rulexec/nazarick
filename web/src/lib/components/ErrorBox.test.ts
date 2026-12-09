import {describe, it, expect, afterEach} from 'vitest';
import {cleanup, render} from '@testing-library/svelte';
import ErrorBox from './ErrorBox.svelte';
import NotFound from './NotFound.svelte';
import {ApiError} from '../api/nazarickApi.js';
import {appContext, endTestApp, startTestApp} from './componentTestHelpers.js';
import {formatScore, formatTime, originText} from '../format.js';
import type {AppStore} from '../../stores/AppStore.js';

describe('ErrorBox', () => {
  afterEach(() => {
    cleanup();
  });

  it('shows nothing when the error is null', () => {
    const screen = render(ErrorBox, {props: {error: null, apiError: null}});

    expect(screen.container.textContent).toBe('');
  });

  it('shows the message of an error that is not an error of the API', () => {
    const screen = render(ErrorBox, {props: {error: 'The daemon is not reachable.', apiError: null}});

    expect(screen.getByRole('alert').textContent).toContain('The daemon is not reachable.');
    expect(screen.container.querySelector('code')).toBeNull();
  });

  it('shows the code, the message and the details of an error of the API', () => {
    const screen = render(ErrorBox, {
      props: {
        error: 'Unknown kind `nope`.',
        apiError: new ApiError('invalid_argument', 'Unknown kind `nope`.', {field: 'kinds'})
      }
    });

    const alert = screen.getByRole('alert');
    expect(alert.querySelector('.code')!.textContent).toBe('invalid_argument');
    expect(alert.querySelector('.message')!.textContent).toBe('Unknown kind `nope`.');
    expect(alert.querySelector('code.details')!.textContent).toBe('{"field":"kinds"}');
  });
});

describe('NotFound', () => {
  let app: AppStore;

  afterEach(() => {
    endTestApp(app);
  });

  it('says that the page does not exist, with the URL', () => {
    ({app} = startTestApp('/nope?kind=task#x'));
    const screen = render(NotFound, {context: appContext(app)});

    expect(screen.getByText('This page does not exist.')).toBeTruthy();
    expect(screen.container.querySelector('code.url')!.textContent).toBe('/nope?kind=task#x');
  });
});

describe('format', () => {
  it('gives the date and the hour of a time in the local time of the browser', () => {
    const date = new Date('2026-12-02T10:00:00Z');
    const pad = (n: number): string => String(n).padStart(2, '0');
    expect(formatTime('2026-12-02T10:00:00Z')).toBe(
      `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`
    );
    expect(formatTime('not a date')).toBe('not a date');
  });

  it('gives a score with two decimals', () => {
    expect(formatScore(1.5)).toBe('1.50');
    expect(formatScore(0.25)).toBe('0.25');
    expect(formatScore(12)).toBe('12.00');
  });

  it('gives the text of the origin of a block', () => {
    expect(originText({human: true})).toBe('human');
    expect(originText({import: 'obsidian'})).toBe('import: obsidian');
    expect(originText({agent: 'coder', workspace: 'host', branch: 'feature-x'})).toBe(
      'agent: coder (host, feature-x)'
    );
  });
});
