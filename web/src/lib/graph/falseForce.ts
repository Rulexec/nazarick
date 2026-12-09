/**
 * The false package `d3-force` of the tests.
 *
 * The real simulation runs on timers: a test cannot tell when its steps come, and a step
 * after the end of a test changes a component that is gone. `src/testSetup.ts` gives this
 * object to each `import` of `d3-force` in the tests. The false simulation has no timer: its
 * listener of `tick` runs one time when the code sets it, and one time on each `tick()` and
 * each `restart()`. On each step, each node moves by one pixel, and a node that a drag fixed
 * goes to its fixed position. The false package counts its calls: a test reads the counts on
 * `falseForce` and compares them.
 */

import {vi} from 'vitest';

/** A node of the false simulation. A node that a drag fixes has `fx` and `fy`: on each step, the node goes to that position. */
interface FalseNode {
  x: number;
  y: number;
  fx?: number | null;
  fy?: number | null;
}

/** A force that is false: each method that sets a value gives the force. */
interface FalseForce {
  strength(): FalseForce;
  id(): FalseForce;
  distance(): FalseForce;
  distanceMax(): FalseForce;
  radius(): FalseForce;
  iterations(): FalseForce;
  initialize(): void;
}

/** A simulation that is false: it counts its calls and moves the nodes by one pixel on each step. */
interface FalseSimulation {
  force(): FalseSimulation;
  on(type: string, listener?: () => void): FalseSimulation;
  tick(times?: number): FalseSimulation;
  restart(): FalseSimulation;
  stop(): FalseSimulation;
  alphaTarget(): FalseSimulation;
  /** With an argument, the simulation keeps the energy for the next step, as the real one does. */
  alpha(value?: number): number;
  velocityDecay(): FalseSimulation;
  alphaMin(): number;
}

/** Makes a force that is false. */
function makeForce(): FalseForce {
  const force: FalseForce = {
    strength: () => force,
    id: () => force,
    distance: () => force,
    distanceMax: () => force,
    radius: () => force,
    iterations: () => force,
    initialize: () => {}
  };
  return force;
}

/** The false package, with the counts of its calls. `reset()` sets the counts to 0. */
export const falseForce = {
  /** The count of the simulations since the last `reset`. */
  simulations: 0,
  /** The count of the calls of `restart` since the last `reset`. */
  restarts: 0,
  /** The count of the calls of `stop` since the last `reset`. */
  stops: 0,
  /** The count of the steps since the last `reset`. */
  ticks: 0,
  /** The count of the calls of `alphaTarget` since the last `reset`. */
  alphaTargets: 0,
  /** The last energy that the code set with `alpha`, or 0. */
  alpha: 0,

  /** Sets the counts to 0. */
  reset(): void {
    this.simulations = 0;
    this.restarts = 0;
    this.stops = 0;
    this.ticks = 0;
    this.alphaTargets = 0;
    this.alpha = 0;
  },

  /** The false `forceSimulation`. */
  forceSimulation(nodes: FalseNode[]): FalseSimulation {
    falseForce.simulations += 1;
    let onTick: (() => void) | null = null;
    const step = (): void => {
      for (const node of nodes) {
        // A node that the drag fixes goes to its fixed position, as in the real simulation.
        node.x = typeof node.fx === 'number' ? node.fx : node.x + 1;
        node.y = typeof node.fy === 'number' ? node.fy : node.y + 1;
      }
      falseForce.ticks += 1;
      onTick?.();
    };
    const simulation: FalseSimulation = {
      force: () => simulation,
      on(type, listener) {
        if (type === 'tick') {
          onTick = listener ?? null;
          // The real simulation gives its first step a moment after its start.
          if (listener !== undefined) {
            step();
          }
        }
        return simulation;
      },
      tick(times = 1) {
        for (let index = 0; index < times; index++) {
          step();
        }
        return simulation;
      },
      restart() {
        falseForce.restarts += 1;
        return simulation.tick();
      },
      stop() {
        falseForce.stops += 1;
        return simulation;
      },
      alphaTarget() {
        falseForce.alphaTargets += 1;
        return simulation;
      },
      alpha(value) {
        if (value !== undefined) {
          falseForce.alpha = value;
        }
        return falseForce.alpha;
      },
      velocityDecay: () => simulation,
      alphaMin: () => 0.001
    };
    return simulation;
  },

  /** The false `forceManyBody`. */
  forceManyBody: vi.fn(() => makeForce()),
  /** The false `forceLink`. */
  forceLink: vi.fn(() => makeForce()),
  /** The false `forceX`. */
  forceX: vi.fn(() => makeForce()),
  /** The false `forceY`. */
  forceY: vi.fn(() => makeForce())
};
