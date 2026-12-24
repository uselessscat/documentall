// What was opened, folded and closed in a workspace. Pure state and
// derivations, the same for types, nodes and folders.

import type { Box } from "./boxes";
import { holds, LAYERS, layerOf, type Layer, type World } from "./elements";
import type { Selection } from "./graph";
import type { Size } from "./layout";

/**
 * Where a box hangs, as a path of segments joined by `/`. A segment is the ID
 * of the element, with `n:` in front of the nodes; none contains a slash.
 */
export type BoxKey = string;
const segmentOf = (id: string) => (layerOf(id) === "nodes" ? `n:${id}` : id);
const idOf = (segment: string) => (segment.startsWith("n:") ? segment.slice(2) : segment);
export const idsOf = (key: BoxKey): string[] => (key ? key.split("/").map(idOf) : []);
const keyOf = (ids: readonly string[]): BoxKey => ids.map(segmentOf).join("/");
export const boxKey = (parent: BoxKey, id: string): BoxKey =>
  parent ? `${parent}/${segmentOf(id)}` : segmentOf(id);

export interface Exploration {
  /** Which elements are shown at all. */
  layers: ReadonlySet<Layer>;
  /** Opened elements and the single box where each one is shown. */
  places: ReadonlyMap<string, BoxKey>;
  /** Opened IDs, most recent first. */
  history: readonly string[];
  /** Opened elements folded back to a plain box. */
  folded: ReadonlySet<string>;
  /** Closed elements: absent from boxes and graph. */
  closed: ReadonlySet<string>;
  /** How many items a box lists, when more than the first page. */
  limits: ReadonlyMap<BoxKey, number>;
  /** Cards that were given another size. */
  sizes: ReadonlyMap<string, Size>;
  /** Number of the last visit to each opened element. */
  seen: ReadonlyMap<string, number>;
  /** Grows with every visit, also when it is to the same element. */
  visits: number;
}

export const EMPTY: Exploration = {
  layers: new Set(LAYERS),
  places: new Map(),
  history: [],
  folded: new Set(),
  closed: new Set(),
  limits: new Map(),
  sizes: new Map(),
  seen: new Map(),
  visits: 0,
};

const without = <T>(set: ReadonlySet<T>, value: T) => new Set([...set].filter((item) => item !== value));

export function toggle<T>(set: ReadonlySet<T>, value: T): Set<T> {
  return set.has(value) ? without(set, value) : new Set([...set, value]);
}

/** The place of an element inside what holds it: its parent, type or folder. */
export function homeKey(state: Exploration, world: World, id: string): BoxKey {
  const path = [id];
  for (let at = id; ; ) {
    const holders = (world.holders.get(at) ?? []).filter(
      (other) =>
        state.layers.has(layerOf(other)) &&
        !path.includes(other) &&
        // The file of a type defines it, but its place is among the types.
        !(layerOf(at) === "types" && layerOf(other) !== "types"),
    );
    // The parent of a node says more than its type; what is open, more still.
    const holder =
      holders.find((other) => state.places.has(other) && layerOf(other) === layerOf(at)) ??
      holders.find((other) => layerOf(other) === layerOf(at)) ??
      holders.find((other) => state.places.has(other)) ??
      holders[0];
    if (!holder || world.tops[layerOf(at)].includes(at) && layerOf(holder) === layerOf(at)) return keyOf(path);
    const place = state.places.get(holder);
    if (place) return `${place}/${keyOf(path)}`;
    path.unshift(holder);
    at = holder;
  }
}

/** Open an element. A new one hangs from `key`, else from what led to it. */
export function visit(
  state: Exploration,
  world: World,
  id: string,
  at: { key?: BoxKey | undefined; from?: string | null } = {},
): Exploration {
  const places = new Map(state.places);
  const layers = new Set([...state.layers, layerOf(id)]);
  if (!places.has(id)) {
    let key = at.key;
    if (!key && (layerOf(id) === "folders" || (at.from && holds(world, id, at.from)))) {
      // Folders and files have one place, their path; and what holds the
      // current card opens in its own place, not below it.
      key = homeKey({ ...state, layers }, world, id);
    }
    if (!key) {
      // Without a known origin (search, graph, link), hang it from the most
      // recently opened neighbor.
      const origin =
        at.from && places.has(at.from)
          ? at.from
          : state.history.find((other) => places.has(other) && world.graph.areNeighbors(other, id));
      key = origin && holds(world, id, origin) ? homeKey(state, world, id) : boxKey((origin && places.get(origin)) || "", id);
    }
    places.set(id, key);
  }
  return {
    ...state,
    layers,
    places,
    history: [id, ...state.history.filter((other) => other !== id)],
    folded: without(state.folded, id),
    closed: without(state.closed, id),
    seen: new Map(state.seen).set(id, state.visits + 1),
    visits: state.visits + 1,
  };
}

/** Take an element away. What was opened from it stays, in the first column. */
export function close(state: Exploration, id: string): Exploration {
  const places = new Map<string, BoxKey>();
  for (const [other, place] of state.places) {
    if (other === id) continue;
    const path = idsOf(place);
    const rest = path.slice(path.indexOf(id) + 1);
    // Drop what was never opened between the closed one and the first opened.
    places.set(other, rest.length === path.length ? place : keyOf(rest.slice(rest.findIndex((item) => state.places.has(item)))));
  }
  return {
    ...state,
    places,
    history: state.history.filter((other) => other !== id),
    folded: without(state.folded, id),
    closed: new Set([...state.closed, id]),
  };
}

/** Follow nodes that have another ID: `names` goes from the old one to the new one. */
export function rename(state: Exploration, names: ReadonlyMap<string, string>): Exploration {
  if (names.size === 0) return state;
  const id = (old: string) => names.get(old) ?? old;
  const key = (old: BoxKey) => keyOf(idsOf(old).map(id));
  const ids = (old: ReadonlySet<string>) => new Set([...old].map(id));
  return {
    ...state,
    places: new Map([...state.places].map(([old, place]) => [id(old), key(place)])),
    history: state.history.map(id),
    folded: ids(state.folded),
    closed: ids(state.closed),
    limits: new Map([...state.limits].map(([old, limit]) => [key(old), limit])),
    sizes: new Map([...state.sizes].map(([old, size]) => [id(old), size])),
    seen: new Map([...state.seen].map(([old, visit]) => [id(old), visit])),
  };
}

/** Forget what a new revision no longer has. */
export function prune(state: Exploration, world: World): Exploration {
  let next = state;
  for (const id of state.history) if (!world.elements.has(id)) next = close(next, id);
  return { ...next, closed: new Set([...next.closed].filter((id) => world.elements.has(id))) };
}

/** The first column when nothing is filtered: what no visible element holds. */
export function topIds(world: World, layers: ReadonlySet<Layer>): string[] {
  const { types, folders, nodes } = world.tops;
  return [
    ...(layers.has("types") ? types : []),
    ...(layers.has("folders") ? folders : []),
    ...(layers.has("nodes") && !layers.has("types")
      ? nodes.filter((id) => !(world.holders.get(id) ?? []).some((other) => layers.has(layerOf(other))))
      : []),
  ];
}

/**
 * Places as they are drawn: without hidden layers, and starting at the first
 * column for what is listed there.
 */
export function seats(state: Exploration, roots: readonly string[]): Map<string, BoxKey> {
  const first = new Set(roots);
  const seated = new Map<string, BoxKey>();
  for (const [id, place] of state.places) {
    if (!state.layers.has(layerOf(id))) continue;
    const path = idsOf(place).filter((item) => state.layers.has(layerOf(item)));
    seated.set(id, keyOf(path.slice(Math.max(0, path.findLastIndex((item) => first.has(item))))));
  }
  return seated;
}

/**
 * While something is filtered, only what hangs from `roots` or was opened
 * after visit number `since`. The rest is back when the filter is gone.
 */
export function narrow(state: Exploration, roots: readonly string[], since: number): Exploration {
  const asked = new Set(roots);
  const places = new Map(
    [...state.places].filter(
      ([id, place]) => (state.seen.get(id) ?? 0) > since || idsOf(place).some((item) => asked.has(item)),
    ),
  );
  return { ...state, places, history: state.history.filter((id) => places.has(id)) };
}

export interface Shown extends Selection {
  /** Visits since each opened element: 0 is the current one. */
  ages: Map<string, number>;
}

/**
 * The graph next to `boxes`: the same elements, plus what the open ones are
 * linked to. The oldest surroundings are dropped first when there is no room.
 */
export function shownGraph(world: World, state: Exploration, boxes: readonly Box[], cap: number): Shown {
  const { graph } = world;
  const visible = (id: string) => state.layers.has(layerOf(id)) && !state.closed.has(id);
  const ages = new Map<string, number>();
  for (const id of state.history) if (graph.hasNode(id) && visible(id)) ages.set(id, ages.size);

  const nodes = new Set(ages.keys());
  let truncated = false;
  const add = (id: string) => {
    if (nodes.has(id)) return;
    if (nodes.size >= cap) truncated = true;
    else nodes.add(id);
  };
  const listed = new Set<string>();
  /** Boxes that hang from each other keep their line. */
  const joined = new Set<string>();
  for (const box of boxes) {
    if (box.type === "more") continue;
    listed.add(box.id);
    joined.add(`${idsOf(box.parent).at(-1) ?? ""} ${box.id}`);
    add(box.id);
  }
  for (const id of ages.keys()) {
    if (state.folded.has(id)) continue;
    graph.forEachEdge(id, (_key, attributes, source, target) => {
      const other = source === id ? target : source;
      // Of what it holds, the graph has what the box lists: no more.
      if (attributes.type === "contains" && source === id && !listed.has(other)) return;
      if (visible(other)) add(other);
    });
  }
  const edges: string[] = [];
  for (const id of nodes) {
    // Links between two that were never opened are noise until one is.
    graph.forEachOutEdge(id, (key, attributes, _source, target) => {
      if (!nodes.has(target)) return;
      const open = ages.has(id) || ages.has(target);
      if (open || (attributes.type === "contains" && joined.has(`${id} ${target}`))) edges.push(key);
    });
  }
  return { nodes: [...nodes], edges, truncated, ages };
}
