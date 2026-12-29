// The forces, step by step and off the page: `layout-worker.ts` runs this in a
// worker, so that however many nodes there are nobody waits for them.

import { liveForces, type Forces, type Link } from "./force-layout";
import type { Point } from "./geometry";

export type Order =
  | {
      type: "start";
      /** Its answers carry it: those of an earlier run are late. */
      run: number;
      ids: string[];
      places: Point[];
      links: Link[];
      radii: number[];
      fixed: string[];
      focus: string | null;
      heat: number;
      /** Every step is shown, at the pace of the eye; else it goes as fast as it can. */
      live: boolean;
    }
  /** The pointer has this node here. */
  | { type: "hold"; id: string; at: Point }
  | { type: "release" }
  | { type: "stop" };

export interface Places {
  run: number;
  /** x and y of each node, in the order in which they were given. */
  places: Float32Array;
  /** Everything is at rest. */
  done: boolean;
}

/** Time of a step of the forces on screen, of a frame, and at most without listening. */
const STEP = 8;
const FRAME = 16;
const SLICE = 24;
/** A layout that takes longer than this is shown while it goes, and how often. */
const PATIENCE = 250;
const NEWS = 100;

/** Takes orders and answers with places, never working for long without listening. */
export function layoutRun(
  answer: (places: Places) => void,
  later: (next: () => void, wait: number) => void = (next, wait) => void setTimeout(next, wait),
  now: () => number = () => performance.now(),
): (order: Order) => void {
  let forces: Forces | null = null;
  let run = 0;
  let live = false;
  let waiting = false;
  let [last, told] = [0, 0];

  const tell = (done: boolean) => {
    if (!forces) return;
    const places = new Float32Array([...forces.places().values()].flatMap(({ x, y }) => [x, y]));
    answer({ run, places, done });
    told = now();
  };
  const go = () => {
    waiting = false;
    if (!forces) return;
    const start = now();
    // The same speed whatever the machine, unless it cannot keep up.
    let steps = live ? Math.min(5, Math.max(1, Math.round((start - last) / STEP))) : Infinity;
    last = start;
    let moving = true;
    while (moving && steps > 0 && now() - start < (live ? FRAME : SLICE)) {
      moving = forces.advance(1);
      steps -= 1;
    }
    if (!moving) {
      tell(true);
      forces = null;
      return;
    }
    if (live || now() - told > NEWS) tell(false);
    next(live ? Math.max(0, FRAME - (now() - start)) : 0);
  };
  const next = (wait: number) => {
    if (waiting) return;
    waiting = true;
    later(go, wait);
  };

  return (order) => {
    switch (order.type) {
      case "start": {
        const { ids, places, links, radii, fixed, focus, heat } = order;
        ({ run, live } = order);
        forces = liveForces(new Map(ids.map((id, index) => [id, places[index] ?? { x: 0, y: 0 }])), links, {
          fixed: new Set(fixed),
          focus,
          heat,
          radii: new Map(ids.map((id, index) => [id, radii[index] ?? 0])),
          onScreen: live,
        });
        last = now();
        told = last + PATIENCE - NEWS;
        return next(0);
      }
      case "hold":
        if (!forces) return;
        forces.hold(order.id, order.at);
        live = true;
        return next(0);
      case "release":
        return forces?.release();
      case "stop":
        forces = null;
    }
  };
}
