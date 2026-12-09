import {describe, it, expect, afterEach, vi} from 'vitest';
import {fireEvent, render} from '@testing-library/svelte';
import SearchPage from './SearchPage.svelte';
import {ApiError} from '../api/nazarickApi.js';
import {appContext, endTestApp, settle, startTestApp} from './componentTestHelpers.js';
import type {ItemHits, SearchInput} from '../api/schemas.js';
import type {AppStore} from '../../stores/AppStore.js';
import type {FalseApi} from '../../stores/testHelpers.js';

const ANSWER: ItemHits[] = [
  {
    id: 7,
    kind: 'memory',
    slug: 'memory-index',
    title: 'The memory index',
    status: 'active',
    project: null,
    score: 3,
    blocks: [
      {
        id: 'abcd1234',
        heading_path: ['Knowledge items', 'Memory'],
        snippet: '... the workforce filter ...',
        truncated: false,
        score: 1.5,
        matched: [
          {term: 'workforce', how: 'exact'},
          {term: 'filter', how: 'stem'}
        ],
        gate: 'g1',
        origin: {human: true},
        phantom: true,
        phantom_for_you: true
      },
      {
        id: 'efgh5678',
        heading_path: [],
        snippet: 'A second block.',
        truncated: false,
        score: 0.25,
        matched: [{term: 'workforce', how: 'typo: workforc'}],
        gate: null,
        origin: {agent: 'coder', workspace: 'host', branch: 'feature-x'},
        phantom: false,
        phantom_for_you: false
      }
    ]
  }
];

describe('SearchPage', () => {
  let app: AppStore;
  let api: FalseApi;

  function start(url = '/search'): void {
    ({app, api} = startTestApp(url));
  }

  afterEach(() => {
    endTestApp(app);
  });

  it('shows the form with the kinds, the projects and the relation types of the description', async () => {
    start();
    api.search.mockResolvedValue({items: [], blocks: 0, truncated: false});

    const screen = render(SearchPage, {context: appContext(app)});
    await settle(() => app.describe.output !== null);

    // The eight kinds are checkboxes, all checked by default.
    const kinds = screen.getAllByRole('checkbox') as HTMLInputElement[];
    expect(kinds.map((input) => input.value)).toEqual(['task', 'memory']);
    expect(kinds.every((input) => input.checked)).toBe(true);
    expect([
      ...(screen.getByLabelText('Project') as HTMLSelectElement).options
    ].map((option) => option.textContent)).toEqual(['Any', 'nazarick']);
    expect([
      ...(screen.getByLabelText('Related type') as HTMLSelectElement).options
    ].map((option) => option.textContent)).toEqual(['Any type', 'see-also']);
    expect((screen.getByLabelText('Limit') as HTMLSelectElement).value).toBe('50');
    expect((screen.getByRole('radio', {name: 'active'}) as HTMLInputElement).checked).toBe(true);
  });

  it('shows the hits of the answer', async () => {
    start('/search?query=workforce');
    api.search.mockResolvedValue({items: ANSWER, blocks: 2, truncated: false});

    const screen = render(SearchPage, {context: appContext(app)});
    await settle(() => app.search.results !== null);

    expect(api.search).toHaveBeenCalledWith({query: 'workforce'} as SearchInput);
    expect((screen.getByLabelText('Query') as HTMLInputElement).value).toBe('workforce');

    expect(screen.getByRole('heading', {name: 'Results'})).toBeTruthy();
    expect(
      screen.getByRole('link', {name: '#7 memory The memory index active'}).getAttribute('href')
    ).toBe('/items/7');
    // The status of the result is a badge.
    const badge = screen.getByRole('link', {name: '#7 memory The memory index active'}).querySelector('.status-badge')!;
    expect(badge.textContent?.trim()).toBe('active');

    const hits = screen.container.querySelectorAll('li.hit');
    expect(hits).toHaveLength(2);
    expect(hits[0]!.querySelector('.score')!.textContent).toBe('1.50');
    expect(screen.getByRole('link', {name: 'abcd1234'}).getAttribute('href')).toBe(
      '/items/7#block-abcd1234'
    );
    expect(hits[0]!.querySelector('.path')!.textContent).toBe('Knowledge items › Memory');
    const badges = [...hits[0]!.querySelectorAll('.badge')].map((badge) => badge.textContent);
    expect(badges).toEqual(['workforce: exact', 'filter: stem']);
    expect(hits[0]!.querySelector('pre.snippet')!.textContent).toBe('... the workforce filter ...');
    // The mark of a phantom block, with its gate.
    expect(hits[0]!.classList.contains('phantom')).toBe(true);
    expect(hits[0]!.querySelector('.gate')!.textContent).toBe('phantom · gate: g1');
    expect(hits[1]!.classList.contains('phantom')).toBe(false);
    expect(hits[1]!.querySelector('.gate')).toBeNull();

    expect(screen.getByText('2 blocks')).toBeTruthy();
    expect(screen.queryByText(/truncated/)).toBeNull();
  });

  it('says that the answer is truncated', async () => {
    start('/search?query=workforce');
    api.search.mockResolvedValue({items: ANSWER, blocks: 2, truncated: true});

    const screen = render(SearchPage, {context: appContext(app)});
    await settle(() => app.search.results !== null);

    expect(
      screen.getByText('The answer is truncated. Increase the limit or make the query more precise.')
    ).toBeTruthy();
  });

  it('says that the answer has no item', async () => {
    start('/search?query=zzz');
    api.search.mockResolvedValue({items: [], blocks: 0, truncated: false});

    const screen = render(SearchPage, {context: appContext(app)});
    await settle(() => app.search.results !== null);

    expect(screen.getByText('No result.')).toBeTruthy();
    expect(screen.getByText('0 blocks')).toBeTruthy();
  });

  it('opens the item, or the page of the item at the block of the hit', async () => {
    start('/search?query=workforce');
    api.search.mockResolvedValue({items: ANSWER, blocks: 2, truncated: false});

    const screen = render(SearchPage, {context: appContext(app)});
    await settle(() => app.search.results !== null);

    await fireEvent.click(screen.getByRole('link', {name: 'abcd1234'}));

    expect(window.location.pathname).toBe('/items/7');
    expect(window.location.hash).toBe('#block-abcd1234');
  });

  it('copies the reference of the id of a result, and the link still opens the item', async () => {
    start('/search?query=workforce');
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      value: {writeText},
      configurable: true
    });
    api.search.mockResolvedValue({items: ANSWER, blocks: 2, truncated: false});

    const screen = render(SearchPage, {context: appContext(app)});
    await settle(() => app.search.results !== null);

    // One result gives one button: the id of a block in each hit has no button.
    expect(screen.getAllByRole('button', {name: /^Copy #/})).toHaveLength(1);

    await fireEvent.click(screen.getByRole('button', {name: 'Copy #7'}));
    await settle(() => screen.queryByRole('button', {name: 'Copied'}) !== null);

    expect(writeText).toHaveBeenCalledWith('#7');
    // The copy stays on the page.
    expect(window.location.pathname).toBe('/search');

    await fireEvent.click(screen.getByRole('link', {name: '#7 memory The memory index active'}));

    expect(window.location.pathname).toBe('/items/7');
  });

  it('writes the form in the URL on each change, and runs the search on submit', async () => {
    start('/search');
    api.search.mockResolvedValue({items: [], blocks: 0, truncated: false});

    const screen = render(SearchPage, {context: appContext(app)});
    await settle(() => app.describe.output !== null);

    const query = screen.getByLabelText('Query') as HTMLInputElement;
    query.value = 'workforce';
    await fireEvent.input(query);
    expect(window.location.search).toBe('?query=workforce');
    expect(api.search).toHaveBeenLastCalledWith({query: 'workforce'} as SearchInput);

    // A kind that is not checked goes in the input; each kind checked gives no key.
    const kinds = screen.getAllByRole('checkbox') as HTMLInputElement[];
    await fireEvent.click(kinds[0]!);
    expect(app.searchRoute.data).toMatchObject({query: 'workforce', kinds: ['memory']});
    await fireEvent.click(kinds[0]!);
    expect(app.searchRoute.data!.kinds).toBeUndefined();

    const project = screen.getByLabelText('Project') as HTMLSelectElement;
    project.value = 'nazarick';
    await fireEvent.change(project);
    const tags = screen.getByLabelText('Tags') as HTMLInputElement;
    tags.value = 'a, b ,';
    await fireEvent.input(tags);
    const relatedTo = screen.getByLabelText('Related to (item id)') as HTMLInputElement;
    relatedTo.value = '7';
    await fireEvent.input(relatedTo);
    const relatedType = screen.getByLabelText('Related type') as HTMLSelectElement;
    expect(relatedType.disabled).toBe(false);
    relatedType.value = 'see-also';
    await fireEvent.change(relatedType);
    const after = screen.getByLabelText('Updated after') as HTMLInputElement;
    after.value = '2026-12-01';
    await fireEvent.input(after);
    const limit = screen.getByLabelText('Limit') as HTMLSelectElement;
    limit.value = '20';
    await fireEvent.change(limit);
    await fireEvent.click(screen.getByRole('radio', {name: 'all'}));

    expect(app.searchRoute.data).toMatchObject({
      query: 'workforce',
      projects: ['nazarick'],
      status: 'all',
      tags: ['a', 'b'],
      relatedTo: 7,
      relatedType: 'see-also',
      updatedAfter: '2026-12-01',
      limit: 20
    });
    expect(window.location.search).toBe(
      '?query=workforce&projects=nazarick&status=all&tags=a%2Cb&related_to=7&related_type=see-also&updated_after=2026-12-01&limit=20'
    );

    // The submit adds an entry in the history of the browser with the form.
    api.search.mockClear();
    await fireEvent.submit(screen.container.querySelector('form')!);
    expect(api.search).toHaveBeenLastCalledWith(app.searchRoute.data);
    expect(app.searchRoute.data!.replaceCounter).toBeUndefined();
  });

  it('reads the form from the URL, and reads it again when the browser goes back', async () => {
    start('/search?query=workforce&kinds=task&limit=100');
    api.search.mockResolvedValue({items: [], blocks: 0, truncated: false});

    const screen = render(SearchPage, {context: appContext(app)});
    await settle(() => app.search.results !== null);

    expect((screen.getByLabelText('Query') as HTMLInputElement).value).toBe('workforce');
    const kinds = screen.getAllByRole('checkbox') as HTMLInputElement[];
    expect(kinds.map((input) => input.checked)).toEqual([true, false]);
    expect((screen.getByLabelText('Limit') as HTMLSelectElement).value).toBe('100');

    // The navigation of the application opens the search with an empty query.
    app.searchRoute.open();
    await settle(() => app.searchRoute.data !== null);
    await settle(() => (screen.getByLabelText('Query') as HTMLInputElement).value === '');
    expect((screen.getByLabelText('Query') as HTMLInputElement).value).toBe('');
    expect(kinds.every((input) => input.checked)).toBe(true);
  });

  it('shows the error of a field near the field', async () => {
    start('/search?query=workforce&kinds=nope');
    api.search.mockRejectedValue(
      new ApiError('invalid_argument', 'Unknown kind `nope`.', {field: 'kinds'})
    );

    const screen = render(SearchPage, {context: appContext(app)});
    await settle(() => app.search.error !== null);

    const field = screen.container.querySelector('fieldset.field.invalid')!;
    expect(field.querySelector('legend')!.textContent).toBe('Kinds');
    expect(field.querySelector('.field-error')!.textContent).toBe('Unknown kind `nope`.');
    // The error is near the field, not above the form.
    expect(screen.container.querySelector('.error-box')).toBeNull();
  });

  it('shows an error without a known field above the form', async () => {
    start('/search?query=workforce');
    api.search.mockRejectedValue(new ApiError('internal', 'The index is not available.'));

    const screen = render(SearchPage, {context: appContext(app)});
    await settle(() => app.search.error !== null);

    const alert = screen.getByRole('alert');
    expect(alert.textContent).toContain('internal');
    expect(alert.textContent).toContain('The index is not available.');
    // The box is before the form.
    expect(
      alert.compareDocumentPosition(screen.container.querySelector('form')!) &
        Node.DOCUMENT_POSITION_FOLLOWING
    ).toBeTruthy();
    expect(screen.container.querySelector('.field-error')).toBeNull();
  });

  it('shows nothing when the query is empty', async () => {
    start('/search');
    api.search.mockResolvedValue({items: ANSWER, blocks: 2, truncated: false});

    const screen = render(SearchPage, {context: appContext(app)});
    await settle(() => app.describe.output !== null);

    expect(api.search).not.toHaveBeenCalled();
    expect(screen.queryByRole('heading', {name: 'Results'})).toBeNull();
  });
});
