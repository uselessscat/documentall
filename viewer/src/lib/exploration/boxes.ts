// What the left side of a workspace shows: a flat list of connected boxes,
// derived from the exploration state. Drawing and placing are separate.

import type { Size } from "../canvas/geometry";
import { cardRank, layerOf } from "../model/ids";
import type { TraceStep } from "../model/trace";
import type { World } from "../model/world";
import { boxKey, idsOf, seats, type BoxKey, type Exploration } from "./explorer";
import { depthStep } from "./fade";

interface Base {
  key: BoxKey;
  /** Box it hangs from; empty in the first column. */
  parent: BoxKey;
}
/** A type, a node or a folder. */
export interface ElementBox extends Base {
  type: "element";
  id: string;
  open: boolean;
  current: boolean;
  /** Fading level by distance, in a trace; absent when it does not fade. */
  fade?: number | undefined;
  /** How it is reached from its parent. */
  via?: string | undefined;
  /** Already open in another place, where pressing it leads. */
  elsewhere?: boolean;
  /** Size given by hand to its card. */
  size?: Size | undefined;
  /** Part of the highlighted path. */
  lit?: boolean;
  /** Listed as closed by Show closed; pressing it restores it. */
  closed?: boolean | undefined;
}
/** Small button box: Show more in a list, or Show closed in the panel. */
export type ActionBoxData = Base & {
  type: "action";
  label: string;
  count: number;
} & ({ action: "more"; listed: number; last: BoxKey } | { action: "closed"; open: boolean });
export type Box = ElementBox | ActionBoxData;

const PAGE = 20;
export const SHOW_CLOSED_KEY = "~closed";

/** The closed elements in a list below their Show closed button, if it is open. */
export function closedBoxes(world: World, state: Exploration, open: boolean): Box[] {
  const closed = [...state.closed].filter((id) => world.elements.has(id)).reverse();
  if (closed.length === 0) return [];
  const toggle: ActionBoxData = {
    type: "action",
    action: "closed",
    key: SHOW_CLOSED_KEY,
    parent: "",
    label: "Show closed",
    count: closed.length,
    open,
  };
  if (!open) return [toggle];
  const items = closed.map((id): ElementBox => ({
    type: "element",
    key: `${SHOW_CLOSED_KEY}:${id}`,
    parent: "",
    id,
    open: false,
    current: false,
    closed: true,
  }));
  return [toggle, ...items];
}

export function nextLimit(state: Exploration, key: BoxKey, listed: number): Exploration {
  return { ...state, limits: new Map(state.limits).set(key, listed + PAGE) };
}

/** The first page of `ids` and those in `kept`, in their order, and what is left. */
function page(state: Exploration, key: BoxKey, kept: ReadonlySet<string>, ids: readonly string[]) {
  const limit = state.limits.get(key) ?? PAGE;
  const listed = ids.slice(0, limit);
  const later = ids.slice(limit);
  const shown = later.filter((id) => kept.has(id));
  return { listed, later: shown, left: later.length - shown.length };
}

function moreBox(parent: BoxKey, listed: readonly string[], left: number): ActionBoxData[] {
  const last = listed.at(-1);
  return left > 0 && last
    ? [
        {
          type: "action",
          action: "more",
          key: boxKeyOfMore(parent),
          parent,
          label: "Show more",
          count: left,
          listed: listed.length,
          last: boxKey(parent, last),
        },
      ]
    : [];
}
const boxKeyOfMore = (parent: BoxKey) => `${parent}/more`;

/**
 * `roots` in the first column, and from each open element what it holds.
 * With `allowed`, nothing outside that set is drawn, also when its parent is open.
 */
export function exploreBoxes(
  world: World,
  state: Exploration,
  roots: readonly string[],
  allowed: ReadonlySet<string> | null = null,
): Box[] {
  const boxes: Box[] = [];
  const visible = (id: string) =>
    state.layers.has(layerOf(id)) && !state.closed.has(id) && world.elements.has(id) && (!allowed || allowed.has(id));
  const first = roots.filter(visible);
  const places = seats(state, first);
  const seated = state.history.filter((id) => places.has(id));
  // What hangs from each box because of something opened below it.
  const kept = new Map<BoxKey, Set<string>>();
  for (const place of places.values()) {
    let parent = "";
    for (const id of idsOf(place)) {
      kept.set(parent, (kept.get(parent) ?? new Set()).add(id));
      parent = boxKey(parent, id);
    }
  }

  function list(parent: BoxKey, ids: readonly string[]) {
    const keep = kept.get(parent) ?? new Set();
    // The first column keeps the order it was given; children follow the
    // order of the cards: folders, types and then instances.
    const order = parent ? [...ids].sort((a, b) => cardRank(a) - cardRank(b)) : ids;
    const own = new Set(order);
    const { listed, later, left } = page(state, parent, keep, order);
    // What was reached by a link comes before what the element holds, except
    // in the first column, where the list is what was asked for.
    const linked = [...keep].filter((id) => !own.has(id) && visible(id));
    const shown = parent ? [...linked, ...listed].sort((a, b) => cardRank(a) - cardRank(b)) : listed;
    for (const id of shown) add(id, parent);
    boxes.push(...moreBox(parent, listed, left));
    for (const id of parent ? later : [...later, ...linked.reverse()]) add(id, parent);
  }
  function add(id: string, parent: BoxKey) {
    const key = boxKey(parent, id);
    // An element is open in one box only; elsewhere it stays a plain box.
    const here = places.get(id) === key;
    const open = here && !state.folded.has(id);
    boxes.push({
      type: "element",
      key,
      parent,
      id,
      open,
      current: here && id === seated[0],
      elsewhere: !here && places.has(id),
      size: state.sizes.get(id),
    });
    list(key, open ? (world.contents.get(id) ?? []).filter(visible) : []);
  }
  list("", first);
  return boxes;
}

export interface TraceOptions {
  path: ReadonlySet<string>;
  via: (step: TraceStep) => string;
  /** With a filter, only these are listed, next to the start. */
  only?: ReadonlySet<string> | null;
}

/** What a trace reaches, each element hanging from the one that led to it. */
export function traceBoxes(
  steps: ReadonlyMap<string, TraceStep>,
  state: Exploration,
  { path, via, only = null }: TraceOptions,
): Box[] {
  const boxes: Box[] = [];
  const reached = Map.groupBy(steps.values(), (step) => (only ? "" : (step.previous ?? "")));
  // The way to everything opened stays visible.
  const needed = new Set<string>();
  for (const id of [...state.history, ...path]) {
    for (let step = steps.get(id); step && !needed.has(step.id);) {
      needed.add(step.id);
      step = step.previous ? steps.get(step.previous) : undefined;
    }
  }
  const current = state.history.find((id) => steps.has(id));
  function add(step: TraceStep, parent: BoxKey) {
    const key = boxKey(parent, step.id);
    boxes.push({
      type: "element",
      key,
      parent,
      id: step.id,
      open: state.history.includes(step.id) && !state.folded.has(step.id),
      current: step.id === current,
      size: state.sizes.get(step.id),
      fade: path.has(step.id) || step.id === current ? 0 : depthStep(step.depth),
      via: via(step) || undefined,
      lit: path.has(step.id),
    });
    if (!only) list(key, reached.get(step.id) ?? []);
  }
  function list(parent: BoxKey, next: readonly TraceStep[]) {
    // The start stays first; the rest follow the order of the cards.
    const order = [...next].sort((a, b) => {
      if ((a.depth === 0) !== (b.depth === 0)) return a.depth === 0 ? -1 : 1;
      return cardRank(a.id) - cardRank(b.id);
    });
    const { listed, later, left } = page(
      state,
      parent,
      needed,
      order.map((step) => step.id),
    );
    for (const id of listed) add(steps.get(id) as TraceStep, parent);
    boxes.push(...moreBox(parent, listed, left));
    for (const id of later) add(steps.get(id) as TraceStep, parent);
  }
  const first = reached.get("") ?? [];
  list("", only ? first.filter((step) => step.depth === 0 || only.has(step.id)) : first);
  return boxes;
}
