// Places the nodes of a graph so that lines cross as little as possible and
// nodes do not overlap. Two moments: `arrange` lays out everything; `extend`
// finds room for new nodes and leaves the others where they are.

import { forceCollide, forceLink, forceManyBody, forceSimulation, forceX, forceY } from "d3-force";
import type { Point } from "./geometry";

type Link = readonly [string, string];
type Places = Map<string, Point>;

const FULL = 2 * Math.PI;
/** Free space around a node, for its symbol and part of its label. */
const ROOM = 28;
const RING_STEP = 40;
/** How many times the usual space a node needs. */
type Room = (id: string) => number;
const usual: Room = () => 1;
const total = (ids: readonly string[], room: Room) => ids.reduce((sum, id) => sum + room(id), 0);

/** Rings that hold leaves around their only neighbor; `count` adds their room. */
function rings(count: number): { inner: number; rings: number; outer: number } {
  if (count === 0) return { inner: 0, rings: 0, outer: 0 };
  // Far enough for the outer lines to pass between the inner nodes.
  const inner = Math.max(100, 2.1 * count);
  // Neighbors in angle go to different rings, so their labels do not touch.
  const needed = count <= 6 ? 1 : Math.min(6, Math.ceil((17.5 * count) / inner));
  return { inner, rings: needed, outer: inner + (needed - 1) * RING_STEP };
}

/** Spread leaves around `center`, away from the directions of other lines. */
function placeLeaves(center: Point, leaves: readonly string[], busy: number[], places: Places, room: Room): void {
  const all = total(leaves, room);
  const { inner, rings: count } = rings(all);
  const sorted = [...busy].sort((a, b) => a - b);
  const margin = Math.min(24 / Math.max(inner, 1), Math.PI / (2 * Math.max(1, sorted.length)));
  const arcs = sorted.map((angle, index) => {
    const next = sorted[index + 1] ?? (sorted[0] ?? 0) + FULL;
    return { from: angle + margin, length: Math.max(0, next - angle - 2 * margin) };
  });
  if (arcs.length === 0) arcs.push({ from: -Math.PI / 2, length: FULL });
  const free = arcs.reduce((sum, arc) => sum + arc.length, 0);
  let used = 0;
  leaves.forEach((id, index) => {
    let at = ((used + room(id) / 2) * free) / all;
    used += room(id);
    let arc = arcs[0] ?? { from: 0, length: FULL };
    for (const candidate of arcs) {
      arc = candidate;
      if (at <= candidate.length) break;
      at -= candidate.length;
    }
    const radius = inner + (index % count) * RING_STEP;
    const angle = arc.from + at;
    places.set(id, { x: center.x + radius * Math.cos(angle), y: center.y + radius * Math.sin(angle) });
  });
}

function neighborhood(nodes: readonly string[], links: readonly Link[]): Map<string, Set<string>> {
  const near = new Map(nodes.map((id) => [id, new Set<string>()]));
  for (const [a, b] of links) {
    if (a === b) continue;
    near.get(a)?.add(b);
    near.get(b)?.add(a);
  }
  return near;
}

const side = (a: Point, b: Point, c: Point) => (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);

function cross(a: Point, b: Point, c: Point, d: Point): boolean {
  // Lines that share an end meet there; that is not a crossing.
  if (a === c || a === d || b === c || b === d) return false;
  return side(a, b, c) > 0 !== side(a, b, d) > 0 && side(c, d, a) > 0 !== side(c, d, b) > 0;
}

function distanceToLine(point: Point, a: Point, b: Point): number {
  const [dx, dy] = [b.x - a.x, b.y - a.y];
  const part = Math.min(1, Math.max(0, ((point.x - a.x) * dx + (point.y - a.y) * dy) / (dx * dx + dy * dy || 1)));
  return Math.hypot(point.x - a.x - part * dx, point.y - a.y - part * dy);
}

export function crossings(places: ReadonlyMap<string, Point>, links: readonly Link[]): number {
  const lines = links.flatMap(([a, b]) => {
    const [from, to] = [places.get(a), places.get(b)];
    return from && to ? [[from, to] as const] : [];
  });
  let sum = 0;
  for (const [index, [a, b]] of lines.entries()) {
    for (let other = index + 1; other < lines.length; other += 1) {
      const line = lines[other];
      if (line && cross(a, b, line[0], line[1])) sum += 1;
    }
  }
  return sum;
}

interface Body extends Point {
  id: string;
  /** Radius of the circle that holds the node and its leaves. */
  reach: number;
}
type Line = readonly [Body, Body];

/** What makes a drawing hard to read; lower is better. */
function mess(bodies: readonly Body[], lines: readonly Line[]): number {
  let sum = 0;
  for (const [index, [a, b]] of lines.entries()) {
    for (let other = index + 1; other < lines.length; other += 1) {
      const line = lines[other];
      if (line && cross(a, b, line[0], line[1])) sum += 1;
    }
    // A line over a node reads as a link of that node.
    for (const body of bodies) {
      if (body !== a && body !== b && distanceToLine(body, a, b) < body.reach * 0.7) sum += 1.5;
    }
  }
  return sum;
}

/** Small seeded generator: the same graph always gets the same drawing. */
function random(seed: number): () => number {
  let state = seed;
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let mixed = Math.imul(state ^ (state >>> 15), 1 | state);
    mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed;
    return ((mixed ^ (mixed >>> 14)) >>> 0) / 4294967296;
  };
}

/** Exchange nodes while that untangles lines. */
function untangle(bodies: Body[], lines: readonly Line[]): void {
  let best = mess(bodies, lines);
  const swap = (a: Body, b: Body) => {
    [a.x, b.x] = [b.x, a.x];
    [a.y, b.y] = [b.y, a.y];
  };
  for (let round = 0; round < 4 && best > 0; round += 1) {
    const before = best;
    for (const [index, a] of bodies.entries()) {
      for (const b of bodies.slice(index + 1)) {
        if (Math.abs(a.reach - b.reach) > 15) continue;
        swap(a, b);
        const now = mess(bodies, lines);
        if (now < best) best = now;
        else swap(a, b);
      }
    }
    if (best === before) break;
  }
}

/** Lay out everything: the connected core first, then leaves around it. */
export function arrange(nodes: readonly string[], links: readonly Link[], room: Room = usual): Places {
  const near = neighborhood(nodes, links);
  const leaves = new Map<string, string[]>();
  const core: string[] = [];
  for (const [id, others] of near) {
    const [only] = others;
    // Of two nodes linked only to each other, the first one is the core.
    const hub = others.size === 1 && only && ((near.get(only)?.size ?? 0) > 1 || only < id) ? only : null;
    if (hub === null) core.push(id);
    else leaves.set(hub, [...(leaves.get(hub) ?? []), id]);
  }
  const reach = (id: string) => rings(total(leaves.get(id) ?? [], room)).outer + ROOM * room(id);
  const spread = Math.sqrt(core.reduce((sum, id) => sum + reach(id) ** 2, 0)) * 1.3;

  let best: { bodies: Body[]; lines: Line[]; score: number } | null = null;
  const attempts = core.length <= 2 ? 1 : core.length <= 40 ? 9 : 3;
  for (let attempt = 0; attempt < attempts; attempt += 1) {
    const next = random(attempt + 1);
    const bodies = core.map((id): Body => {
      const [angle, radius] = [next() * FULL, Math.sqrt(next()) * spread];
      return { id, reach: reach(id), x: radius * Math.cos(angle), y: radius * Math.sin(angle) };
    });
    const byId = new Map(bodies.map((body) => [body.id, body]));
    const lines = bodies.flatMap((body) =>
      [...(near.get(body.id) ?? [])].flatMap((id): Line[] => {
        const other = byId.get(id);
        return other && body.id < id ? [[body, other]] : [];
      }),
    );
    const simulation = forceSimulation(bodies)
      .force(
        "link",
        forceLink<Body, { source: Body; target: Body }>(
          lines.map(([source, target]) => ({ source, target })),
        ).distance(({ source, target }) => source.reach + target.reach + 10),
      )
      .force("charge", forceManyBody<Body>().strength((body) => -700 - 6 * body.reach).distanceMax(2000))
      .force("x", forceX().strength(0.06))
      .force("y", forceY().strength(0.08))
      .stop()
      .tick(220);
    // Nodes pass through each other until now, which is what untangles them.
    simulation
      .force("collide", forceCollide<Body>((body) => body.reach + 6).iterations(3))
      .alpha(0.15)
      .tick(50);
    const score = mess(bodies, lines);
    if (!best || score < best.score) best = { bodies, lines, score };
    if (score === 0) break;
  }
  if (!best) return new Map();
  if (core.length <= 40) untangle(best.bodies, best.lines);

  const places: Places = new Map(best.bodies.map(({ id, x, y }) => [id, { x, y }]));
  for (const [hub, ids] of leaves) {
    const center = places.get(hub);
    if (center) placeLeaves(center, ids, directions(hub, near, places), places, room);
  }
  return places;
}

/** Angles of the lines from `id` to the neighbors already placed. */
function directions(id: string, near: ReadonlyMap<string, Set<string>>, places: Places): number[] {
  const center = places.get(id);
  if (!center) return [];
  return [...(near.get(id) ?? [])].flatMap((other) => {
    const place = places.get(other);
    return place ? [Math.atan2(place.y - center.y, place.x - center.x)] : [];
  });
}

/** The nearest place to `base` with a free circle and the clearest lines. */
function findRoom(
  base: Point,
  room: number,
  from: number,
  others: readonly (Point & { room: number })[],
  linked: readonly Point[],
  lines: readonly (readonly [Point, Point])[],
): Point {
  let best = { cost: Number.POSITIVE_INFINITY, place: { x: base.x + from, y: base.y } };
  for (let distance = from; distance < best.cost && distance < from + 6000; distance += 45) {
    for (let turn = 0; turn < 32; turn += 1) {
      const angle = (turn / 32) * FULL;
      const place = { x: base.x + distance * Math.cos(angle), y: base.y + distance * Math.sin(angle) };
      if (others.some((other) => Math.hypot(other.x - place.x, other.y - place.y) < room + ROOM * other.room)) continue;
      let cost = distance;
      for (const end of linked) {
        for (const [a, b] of lines) if (cross(place, end, a, b)) cost += 120;
        for (const other of others) if (other !== end && distanceToLine(other, place, end) < 14) cost += 90;
      }
      if (cost < best.cost) best = { cost, place };
    }
  }
  return best.place;
}

/**
 * Add nodes to a drawing. Only `focus`, the node just opened, may move: away
 * from its old neighbors, to where its own fit. `fixed` nodes never do.
 */
export function extend(
  known: ReadonlyMap<string, Point>,
  nodes: readonly string[],
  links: readonly Link[],
  options: { focus?: string | null; fixed?: ReadonlySet<string>; room?: Room } = {},
): Places {
  const { focus = null, fixed = new Set(), room = usual } = options;
  const places: Places = new Map();
  for (const id of nodes) {
    const place = known.get(id);
    if (place) places.set(id, place);
  }
  const fresh = nodes.filter((id) => !places.has(id));
  if (fresh.length === 0) return places;
  if (places.size === 0) return arrange(nodes, links, room);

  const near = neighborhood(nodes, links);
  const linesNow = () =>
    links.flatMap(([a, b]) => {
      const [from, to] = [places.get(a), places.get(b)];
      return from && to ? [[from, to] as const] : [];
    });
  const linkedTo = (id: string) => [...(near.get(id) ?? [])].flatMap((other) => places.get(other) ?? []);
  const middle = () => {
    const all = [...places.values()];
    const sum = all.reduce((acc, { x, y }) => ({ x: acc.x + x, y: acc.y + y }), { x: 0, y: 0 });
    return { x: sum.x / all.length, y: sum.y / all.length };
  };
  const placed = () => [...places].map(([id, place]) => ({ id, ...place, room: room(id) }));
  const settle = (id: string, around: number) => {
    places.delete(id);
    // Next to its most connected neighbor, or on the outside.
    const hub = [...(near.get(id) ?? [])]
      .filter((other) => places.has(other))
      .sort((a, b) => (near.get(b)?.size ?? 0) - (near.get(a)?.size ?? 0))[0];
    const base = (hub && places.get(hub)) || middle();
    places.set(id, findRoom(base, around, around + 60, placed(), linkedTo(id), linesNow()));
  };

  const own = focus ? fresh.filter((id) => id !== focus && near.get(focus)?.has(id)) : [];
  // Mostly new content is a new drawing.
  if (fresh.length - own.length > 40) return arrange(nodes, links, room);
  if (focus && near.has(focus)) {
    const around = rings(total(own, room)).outer;
    const at = places.get(focus);
    const crowded = at
      ? own.length > 0 &&
        placed().some((other) => other.id !== focus && Math.hypot(other.x - at.x, other.y - at.y) < around + ROOM * other.room)
      : true;
    if (crowded && !fixed.has(focus)) settle(focus, around);
    const center = places.get(focus);
    if (center) placeLeaves(center, own, directions(focus, near, places), places, room);
  }
  // The rest, each next to something already placed when possible.
  let pending = fresh.filter((id) => !places.has(id));
  while (pending.length > 0) {
    const ready = pending.filter((id) => linkedTo(id).length > 0);
    for (const id of ready.length > 0 ? ready : pending.slice(0, 1)) settle(id, 20 * room(id));
    pending = pending.filter((id) => !places.has(id));
  }
  return places;
}
