import {makeAutoObservable} from 'mobx';
import {ApiError, type NazarickApi} from '../lib/api/nazarickApi.js';
import {yieldPromise} from '../util/async.js';
import type {
  DescribeKind,
  DescribeOutput,
  DescribeRelationType,
  Kind,
  Status
} from '../lib/api/schemas.js';
import {apiErrorOf, errorMessage} from './errors.js';

/**
 * The store of `describe`: what this Nazarick knows.
 *
 * `AppStore.start()` calls `load` one time. The pages read the kinds, the statuses, the
 * projects and the relation types for their forms.
 */
export class DescribeStore {
  /** The answer of `/api/describe`, or `null` before the first load. */
  output: DescribeOutput | null = null;
  loading: boolean = false;
  /** The message of the error of the last load, or `null`. */
  error: string | null = null;
  /** The error of the API when the last load failed with an `ApiError`, or `null`. */
  apiError: ApiError | null = null;

  #api: NazarickApi;
  /** Grows on each load: the store drops the answer of a load that is not the last. */
  #loadCounter = 0;

  constructor(options: {api: NazarickApi}) {
    this.#api = options.api;
    makeAutoObservable(this);
  }

  /** The names of the kinds, in the order of the specification. */
  get kinds(): Kind[] {
    return this.output?.kinds.map((kind) => kind.name) ?? [];
  }

  /** The statuses of a kind, in order. An unknown kind gives an empty list. */
  statusesOf(kind: string): Status[] {
    return this.kindOf(kind)?.statuses ?? [];
  }

  /** The description of a kind, or `null` for an unknown kind. */
  kindOf(kind: string): DescribeKind | null {
    return this.output?.kinds.find((candidate) => candidate.name === kind) ?? null;
  }

  /** The names of the projects. */
  get projects(): string[] {
    return this.output?.projects.map((project) => project.name) ?? [];
  }

  /** The names of the relation types: the built-in types, then the types of the config. */
  get relationTypes(): string[] {
    return this.output?.relation_types.map((type) => type.name) ?? [];
  }

  /** The description of a relation type, or `null` for an unknown type. */
  relationTypeOf(name: string): DescribeRelationType | null {
    return this.output?.relation_types.find((type) => type.name === name) ?? null;
  }

  /** Loads the description. */
  *load(): Generator<unknown, void, unknown> {
    const loadId = ++this.#loadCounter;
    this.loading = true;
    this.error = null;
    this.apiError = null;

    try {
      this.output = yield* yieldPromise(this.#api.describe());
    } catch (error) {
      if (loadId !== this.#loadCounter) {
        return;
      }
      this.error = errorMessage(error);
      this.apiError = apiErrorOf(error);
    } finally {
      if (loadId === this.#loadCounter) {
        this.loading = false;
      }
    }
  }

  /** Stops the store: an answer of a load that is not done does not change the store. */
  dispose(): void {
    ++this.#loadCounter;
  }
}
