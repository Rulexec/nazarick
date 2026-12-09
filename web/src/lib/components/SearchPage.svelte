<script lang="ts">
  // The page of the search (the page `/search`): the form and the results.
  //
  // The form has its local copy of the input (`form`, a `$state`). Each change of a field
  // writes the input in the URL (`app.search.updateInput`), and the store runs the search
  // when the data of the route changes. The button `Search` adds an entry in the history
  // of the browser (`app.search.submit`). When the data of the route changes from outside
  // (the button Back), the form reads it again.
  import {getAppStore} from '../../context.js';
  import type {Kind, SearchInput} from '../api/schemas.js';
  import {formatScore} from '../format.js';
  import {mobxObservable} from '../../util/mobxObservable.svelte.js';
  import {itemHref} from '../../stores/routes/ItemRoute.js';
  import CopyId from './CopyId.svelte';
  import ErrorBox from './ErrorBox.svelte';
  import StatusBadge from './StatusBadge.svelte';

  const app = getAppStore();

  const results = mobxObservable(() => app.search.results);
  const loading = mobxObservable(() => app.search.loading);
  const error = mobxObservable(() => app.search.error);
  const apiError = mobxObservable(() => app.search.apiError);
  const fieldError = mobxObservable(() => app.search.fieldError);
  const kinds = mobxObservable(() => app.describe.kinds);
  const projects = mobxObservable(() => app.describe.projects);
  const relationTypes = mobxObservable(() => app.describe.relationTypes);
  const routeData = mobxObservable(() => app.searchRoute.data);

  /** The limits that the form proposes. The API is 50 by default and 100 at most. */
  const LIMITS: readonly string[] = ['20', '50', '100'];

  /** The limit that the form shows when the URL has no limit: the default of the API. */
  const DEFAULT_LIMIT = '50';

  /** The status that the form shows when the URL has no status: the default of the API. */
  const DEFAULT_STATUS = 'active';

  /** The names of the fields of the form that the error of an API can name. */
  const FIELDS_WITH_ERROR: readonly string[] = ['query', 'kinds', 'status', 'limit', 'related_to'];

  /** The fields of the form that hold a text. */
  type TextField =
    | 'query'
    | 'project'
    | 'status'
    | 'tags'
    | 'mentions'
    | 'relatedTo'
    | 'relatedType'
    | 'updatedAfter'
    | 'updatedBefore'
    | 'limit';

  /** The form of the search: texts and lists for the inputs. */
  interface SearchForm {
    query: string;
    /** The checked kinds. `null` when each kind is checked (the default of the API). */
    kinds: Kind[] | null;
    /** The project. An empty text gives any project. */
    project: string;
    status: 'active' | 'all';
    /** The tags, separated by commas. */
    tags: string;
    /** The mentions, separated by commas. */
    mentions: string;
    /** The digits of the id of the item of the relations. */
    relatedTo: string;
    /** The type of the relation. An empty text gives any type. */
    relatedType: string;
    /** A date (`YYYY-MM-DD`), or an empty text. */
    updatedAfter: string;
    updatedBefore: string;
    limit: string;
  }

  /** The input of the data of a route, without the counter of the route. */
  function inputOfData(data: SearchInput & { replaceCounter?: number }): SearchInput {
    const { replaceCounter: _replaceCounter, ...input } = data;
    return input;
  }

  /** The key of an input: the input as JSON, to compare two inputs. */
  function keyOf(input: SearchInput): string {
    return JSON.stringify(input);
  }

  /** The names of a list in a text field: the texts between the commas, without spaces. */
  function listOf(text: string): string[] {
    return text
      .split(',')
      .map((name) => name.trim())
      .filter((name) => name !== '');
  }

  /** Makes the form from the input of the URL. */
  function formOf(input: SearchInput): SearchForm {
    return {
      query: input.query,
      kinds: input.kinds ?? null,
      project: input.projects?.[0] ?? '',
      status: input.status === 'all' ? 'all' : DEFAULT_STATUS,
      tags: input.tags?.join(', ') ?? '',
      mentions: input.mentions?.join(', ') ?? '',
      relatedTo: input.relatedTo !== undefined ? String(input.relatedTo) : '',
      relatedType: input.relatedType ?? '',
      updatedAfter: input.updatedAfter ?? '',
      updatedBefore: input.updatedBefore ?? '',
      limit:
        input.limit !== undefined && LIMITS.includes(String(input.limit))
          ? String(input.limit)
          : DEFAULT_LIMIT
    };
  }

  /** Makes the input of the search from the form. A field with no value is absent, and a
   * field with the default of the API (`status` active, `limit` 50) is absent too. */
  function inputOf(form: SearchForm): SearchInput {
    const input: SearchInput = { query: form.query };
    if (form.kinds !== null) {
      input.kinds = [...form.kinds];
    }
    if (form.project !== '') {
      input.projects = [form.project];
    }
    if (form.status !== DEFAULT_STATUS) {
      input.status = form.status;
    }
    const tags = listOf(form.tags);
    if (tags.length > 0) {
      input.tags = tags;
    }
    const mentions = listOf(form.mentions);
    if (mentions.length > 0) {
      input.mentions = mentions;
    }
    const relatedTo = Number(form.relatedTo);
    if (form.relatedTo !== '' && Number.isInteger(relatedTo) && relatedTo > 0) {
      input.relatedTo = relatedTo;
      if (form.relatedType !== '') {
        input.relatedType = form.relatedType;
      }
    }
    if (form.updatedAfter !== '') {
      input.updatedAfter = form.updatedAfter;
    }
    if (form.updatedBefore !== '') {
      input.updatedBefore = form.updatedBefore;
    }
    if (form.limit !== DEFAULT_LIMIT) {
      input.limit = Number(form.limit);
    }
    return input;
  }

  /** The input of the URL when the page opens: the form starts from it. */
  const initialForm = formOf(routeData() ?? { query: '' });

  /** The local copy of the input, from the data of the route. */
  let form = $state<SearchForm>(initialForm);

  /**
   * The key of the input that the form wrote last in the route. When the data of the route
   * has that key, the change comes from the form: the form does not read the data again.
   */
  let writtenKey: string | null = keyOf(inputOf(initialForm));

  $effect(() => {
    const data = routeData();
    if (data === null) {
      return;
    }
    const input = inputOfData(data);
    if (keyOf(input) === writtenKey) {
      return;
    }
    // The data comes from outside the form: the button Back, or a link of the page.
    writtenKey = keyOf(input);
    form = formOf(input);
  });

  /** Writes the form in the URL. */
  function changed(): void {
    const input = inputOf(form);
    writtenKey = keyOf(input);
    app.search.updateInput(input);
  }

  /** Sets a field of the form from an input of the page, then writes the form in the URL. */
  function setField(name: TextField, value: string): void {
    form[name] = value as never;
    changed();
  }

  /** Runs the search: the URL and the history of the browser get the input. */
  function submit(event: SubmitEvent): void {
    event.preventDefault();
    const input = inputOf(form);
    writtenKey = keyOf(input);
    app.search.submit(input);
  }

  /** `true` when the kind is checked: each kind is checked when `form.kinds` is `null`. */
  function kindChecked(kind: Kind): boolean {
    return form.kinds === null || form.kinds.includes(kind);
  }

  function toggleKind(kind: Kind, checked: boolean): void {
    const all = app.describe.kinds;
    const current = form.kinds ?? [...all];
    const next = checked ? [...current, kind] : current.filter((name) => name !== kind);
    form.kinds = next.length === all.length && all.every((name) => next.includes(name))
      ? null
      : next;
    changed();
  }

  /** The name of the field of the error when the form has that field, or `null`. */
  let errorField = $derived(
    fieldError() !== null && FIELDS_WITH_ERROR.includes(fieldError()!) ? fieldError() : null
  );

  /** `true` when the field of the form shows the error of the API. */
  function hasFieldError(name: string): boolean {
    return errorField === name;
  }
</script>

<h1>Search</h1>

{#if errorField === null}
  <ErrorBox error={error()} apiError={apiError()} />
{/if}

<form class="search-form" onsubmit={submit} novalidate>
  <div class="field" class:invalid={hasFieldError('query')}>
    <label for="search-query">Query</label>
    <input
      id="search-query"
      type="text"
      name="query"
      value={form.query}
      oninput={(event) => setField('query', event.currentTarget.value)}
    />
    {#if hasFieldError('query')}<p class="field-error" role="alert">{error()}</p>{/if}
  </div>

  <fieldset class="field" class:invalid={hasFieldError('kinds')}>
    <legend>Kinds</legend>
    {#each kinds() as kind (kind)}
      <label class="check">
        <input
          type="checkbox"
          name="kinds"
          value={kind}
          checked={kindChecked(kind)}
          onchange={(event) => toggleKind(kind, event.currentTarget.checked)}
        />
        {kind}
      </label>
    {/each}
    {#if hasFieldError('kinds')}<p class="field-error" role="alert">{error()}</p>{/if}
  </fieldset>

  <div class="field">
    <label for="search-project">Project</label>
    <select
      id="search-project"
      name="projects"
      value={form.project}
      onchange={(event) => setField('project', event.currentTarget.value)}
    >
      <option value="">Any</option>
      {#each projects() as name (name)}
        <option value={name}>{name}</option>
      {/each}
    </select>
  </div>

  <fieldset class="field" class:invalid={hasFieldError('status')}>
    <legend>Status</legend>
    <label class="check">
      <input
        type="radio"
        name="status"
        value="active"
        checked={form.status === 'active'}
        onchange={() => setField('status', 'active')}
      />
      active
    </label>
    <label class="check">
      <input
        type="radio"
        name="status"
        value="all"
        checked={form.status === 'all'}
        onchange={() => setField('status', 'all')}
      />
      all
    </label>
    {#if hasFieldError('status')}<p class="field-error" role="alert">{error()}</p>{/if}
  </fieldset>

  <div class="field">
    <label for="search-tags">Tags</label>
    <input
      id="search-tags"
      type="text"
      name="tags"
      placeholder="a, b"
      value={form.tags}
      oninput={(event) => setField('tags', event.currentTarget.value)}
    />
  </div>

  <div class="field">
    <label for="search-mentions">Mentions</label>
    <input
      id="search-mentions"
      type="text"
      name="mentions"
      placeholder="a, b"
      value={form.mentions}
      oninput={(event) => setField('mentions', event.currentTarget.value)}
    />
  </div>

  <div class="field" class:invalid={hasFieldError('related_to')}>
    <label for="search-related-to">Related to (item id)</label>
    <input
      id="search-related-to"
      type="text"
      inputmode="numeric"
      name="related_to"
      value={form.relatedTo}
      oninput={(event) => setField('relatedTo', event.currentTarget.value)}
    />
    {#if hasFieldError('related_to')}<p class="field-error" role="alert">{error()}</p>{/if}
  </div>

  <div class="field">
    <label for="search-related-type">Related type</label>
    <select
      id="search-related-type"
      name="related_type"
      value={form.relatedType}
      disabled={form.relatedTo === ''}
      onchange={(event) => setField('relatedType', event.currentTarget.value)}
    >
      <option value="">Any type</option>
      {#each relationTypes() as name (name)}
        <option value={name}>{name}</option>
      {/each}
    </select>
  </div>

  <div class="field">
    <label for="search-updated-after">Updated after</label>
    <input
      id="search-updated-after"
      type="date"
      name="updated_after"
      value={form.updatedAfter}
      oninput={(event) => setField('updatedAfter', event.currentTarget.value)}
    />
  </div>

  <div class="field">
    <label for="search-updated-before">Updated before</label>
    <input
      id="search-updated-before"
      type="date"
      name="updated_before"
      value={form.updatedBefore}
      oninput={(event) => setField('updatedBefore', event.currentTarget.value)}
    />
  </div>

  <div class="field" class:invalid={hasFieldError('limit')}>
    <label for="search-limit">Limit</label>
    <select
      id="search-limit"
      name="limit"
      value={form.limit}
      onchange={(event) => setField('limit', event.currentTarget.value)}
    >
      {#each LIMITS as limit (limit)}
        <option value={limit}>{limit}</option>
      {/each}
    </select>
    {#if hasFieldError('limit')}<p class="field-error" role="alert">{error()}</p>{/if}
  </div>

  <p class="actions">
    <button type="submit">Search</button>
    {#if loading()}
      <span class="loading">Searching...</span>
    {/if}
  </p>
</form>

{#if results() !== null}
  <section class="results">
    <h2>Results</h2>
    {#if results()!.items.length === 0}
      <p class="empty">No result.</p>
    {:else}
      {#each results()!.items as item (item.id)}
        <section class="result">
          <h3>
            <a class="link" href={itemHref(String(item.id))}>
              #{item.id} {item.kind} {item.title}
              <StatusBadge status={item.status} kind={item.kind} />
            </a><CopyId id={item.id} />
          </h3>
          <ul class="hits">
            {#each item.blocks as hit (hit.id)}
              <li class="hit" class:phantom={hit.phantom}>
                <div class="hit-header">
                  <span class="score" title="score">{formatScore(hit.score)}</span>
                  <a class="link block-id" href={itemHref(String(item.id), { hash: 'block-' + hit.id })}>
                    {hit.id}
                  </a>
                  {#if hit.heading_path.length > 0}
                    <span class="path">{hit.heading_path.join(' › ')}</span>
                  {/if}
                  {#if hit.phantom}
                    <span class="gate">phantom · gate: {hit.gate ?? '-'}</span>
                  {/if}
                </div>
                <ul class="badges">
                  {#each hit.matched as matched (matched.term + matched.how)}
                    <li class="badge">{matched.term}: {matched.how}</li>
                  {/each}
                </ul>
                <pre class="snippet">{hit.snippet}</pre>
              </li>
            {/each}
          </ul>
        </section>
      {/each}
    {/if}
    <p class="footer">{results()!.blocks} blocks</p>
    {#if results()!.truncated}
      <p class="truncated">
        The answer is truncated. Increase the limit or make the query more precise.
      </p>
    {/if}
  </section>
{/if}
