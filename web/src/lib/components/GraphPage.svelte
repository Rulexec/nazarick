<script lang="ts">
  // The page of the graph (the page `/graph`): the form of the filters, the legend, and the
  // drawing.
  //
  // The form has its local copy of the filters (`form`, a `$state`). Each change of a control
  // writes the filters in the URL (`app.graph.setFilters`), and the store loads the graph
  // when the data of the route changes. When the data of the route changes from outside (the
  // button Back), the form reads it again.
  import {getAppStore} from '../../context.js';
  import type {Kind} from '../api/schemas.js';
  import type {GraphFilters} from '../api/nazarickApi.js';
  import {mobxObservable} from '../../util/mobxObservable.svelte.js';
  import type {GraphFilterChanges} from '../../stores/routes/GraphRoute.js';
  import ErrorBox from './ErrorBox.svelte';
  import ForceGraph from './ForceGraph.svelte';

  const app = getAppStore();

  const graph = mobxObservable(() => app.graph.graph);
  const loading = mobxObservable(() => app.graph.loading);
  const error = mobxObservable(() => app.graph.error);
  const apiError = mobxObservable(() => app.graph.apiError);
  const kinds = mobxObservable(() => app.describe.kinds);
  const describeKinds = mobxObservable(() => app.describe.output?.kinds ?? []);
  const projects = mobxObservable(() => app.describe.projects);
  const relationTypes = mobxObservable(() => app.describe.relationTypes);
  const routeData = mobxObservable(() => app.graphRoute.data);

  /** The five groups of the statuses, for the legend. */
  const GROUPS: readonly {name: string; label: string}[] = [
    {name: 'todo', label: 'todo: the first status of a kind'},
    {name: 'doing', label: 'doing: a status that is not terminal'},
    {name: 'done', label: 'done: a status that is terminal'},
    {name: 'stopped', label: 'stopped: a status that stops the work'},
    {name: 'other', label: 'other'}
  ];

  /** The names of the colours of the eight kinds, in the order of the specification. */
  const KINDS: readonly Kind[] = ['task', 'plan', 'ticket', 'branch', 'pr', 'memory', 'skill', 'doc'];

  /** The form of the graph: the filters as the controls show them. */
  interface GraphForm {
    /** The checked kinds. An empty list gives each kind. */
    kinds: Kind[];
    /** The status: empty for each status, `active`, or the name of one status. */
    status: string;
    /** The project. An empty text gives each project. */
    project: string;
    /** The checked types of relation. An empty list gives each type. */
    types: string[];
  }

  /** The form from the filters of the URL. A list of several statuses gives the empty text. */
  function formOf(filters: GraphFilters): GraphForm {
    const status = filters.status;
    return {
      kinds: [...(filters.kinds ?? [])] as Kind[],
      status: status === undefined ? '' : Array.isArray(status) ? (status[0] ?? '') : status === 'all' ? '' : status,
      project: filters.project ?? '',
      types: [...(filters.types ?? [])]
    };
  }

  /** The changes for the route from the form. A filter with no value is absent: it is removed. */
  function changesOf(form: GraphForm): GraphFilterChanges {
    return {
      kinds: form.kinds.length > 0 ? [...form.kinds] : [],
      status:
        form.status === '' ? null : form.status === 'active' ? 'active' : [form.status],
      project: form.project,
      types: form.types.length > 0 ? [...form.types] : []
    };
  }

  /** The key of the filters of the form, as JSON: to compare two forms. */
  function keyOf(form: GraphForm): string {
    return JSON.stringify(form);
  }

  /** The input of the URL when the page opens: the form starts from it. */
  const initialForm = formOf(routeData() ?? {});

  /** The local copy of the filters, from the data of the route. */
  let form = $state<GraphForm>(initialForm);

  /**
   * The key of the filters that the form wrote last in the route. When the data of the route
   * gives that key, the change comes from the form: the form does not read the data again.
   */
  let writtenKey: string | null = keyOf(initialForm);

  $effect(() => {
    const data = routeData();
    if (data === null) {
      return;
    }
    const next = formOf(data);
    const key = keyOf(next);
    if (key === writtenKey) {
      return;
    }
    // The data comes from outside the form: the button Back, or a link of the page.
    writtenKey = key;
    form = next;
  });

  /** Writes the form in the URL. */
  function changed(): void {
    writtenKey = keyOf(form);
    app.graph.setFilters(changesOf(form));
  }

  /** Toggles a name in a list of the form. An empty list gives each name. */
  function toggle(list: 'kinds' | 'types', name: string, checked: boolean): void {
    const current = form[list];
    const next = checked ? [...current, name] : current.filter((item) => item !== name);
    form[list] = next as never;
    changed();
  }

  /** Removes the four filters. */
  function reset(): void {
    form = {kinds: [], status: '', project: '', types: []};
    changed();
  }

  /** `true` when a checkbox of a kind or of a type is checked. */
  function checked(name: 'kinds' | 'types', value: string): boolean {
    return form[name].includes(value as never);
  }

  /** The nodes and the arrows of the drawing, or empty lists before the load. */
  const nodes = $derived(graph()?.nodes ?? []);
  const edges = $derived(graph()?.edges ?? []);
  const hasGraph = $derived(graph() !== null);
</script>

<h1>Graph</h1>

<ErrorBox error={error()} apiError={apiError()} />

<form class="graph-form" novalidate>
  <fieldset class="field">
    <legend>Kinds</legend>
    {#each kinds() as kind (kind)}
      <label class="check">
        <input
          type="checkbox"
          name="kind"
          value={kind}
          checked={checked('kinds', kind)}
          onchange={(event) => toggle('kinds', kind, event.currentTarget.checked)}
        />
        {kind}
      </label>
    {/each}
  </fieldset>

  <div class="field">
    <label for="graph-status">Status</label>
    <select
      id="graph-status"
      name="status"
      value={form.status}
      onchange={(event) => {
        form.status = event.currentTarget.value;
        changed();
      }}
    >
      <option value="">All statuses</option>
      <option value="active">Active</option>
      {#each describeKinds() as kind (kind.name)}
        <optgroup label={kind.name}>
          {#each kind.statuses as status (status)}
            <option value={status}>{kind.name}: {status}</option>
          {/each}
        </optgroup>
      {/each}
    </select>
  </div>

  <div class="field">
    <label for="graph-project">Project</label>
    <select
      id="graph-project"
      name="project"
      value={form.project}
      onchange={(event) => {
        form.project = event.currentTarget.value;
        changed();
      }}
    >
      <option value="">Any</option>
      {#each projects() as name (name)}
        <option value={name}>{name}</option>
      {/each}
    </select>
  </div>

  <fieldset class="field">
    <legend>Relation types</legend>
    {#each relationTypes() as name (name)}
      <label class="check">
        <input
          type="checkbox"
          name="type"
          value={name}
          checked={checked('types', name)}
          onchange={(event) => toggle('types', name, event.currentTarget.checked)}
        />
        {name}
      </label>
    {/each}
  </fieldset>

  <p class="actions">
    <button type="button" onclick={reset}>Reset</button>
    {#if loading()}
      <span class="loading">Loading the graph...</span>
    {/if}
  </p>
</form>

<section class="graph-legend" aria-label="Legend">
  <h2>Legend</h2>
  <ul class="graph-legend-kinds">
    {#each KINDS as kind (kind)}
      <li><span class="graph-swatch" data-kind={kind} aria-hidden="true"></span>{kind}</li>
    {/each}
  </ul>
  <ul class="graph-legend-groups">
    {#each GROUPS as group (group.name)}
      <li>
        <span class="graph-swatch-ring" data-group={group.name} aria-hidden="true"></span>{group.label}
      </li>
    {/each}
  </ul>
</section>

{#if hasGraph}
  <p class="graph-count">{nodes.length} nodes, {edges.length} arrows</p>
  {#if nodes.length === 0}
    <p class="empty">No node.</p>
  {:else}
    <ForceGraph {nodes} {edges} />
  {/if}
{/if}
