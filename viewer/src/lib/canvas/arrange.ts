// Places the nodes of a graph so that lines cross as little as possible and
// nodes do not overlap. Two moments: `arrange` lays out everything; `extend`
// finds room for new nodes and leaves the others where they are.

import { forceCollide, forceLink, forceManyBody, forceSimulation, forceX, forceY } from "d3-force";
import type { Point } from "./geometry";
import { separate } from "./separate";

type Link = readonly [string, string];
type Places = Map<string, Point>;

const FULL = 2 * Math.PI;
/** Free space around a node, for its symbol and part of its label. */
const ROOM = 28;
const RING_STEP = 40;
/** How many times the usual space a node needs. */
type Room = (id: string) => number;
const usual: Room = () => 1;
/** Pixels that the name of a node takes at any zoom, if it is always there. */
type Names = (id: string) => number;
const nameless: Names = () => 0;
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

/** How many circles a node would need if its shared lines left it no arc. */
const TIGHTEST = 3;

/** Spread leaves around `center`, away from the directions of other lines. */
function placeLeaves(center: Point, leaves: readonly string[], busy: number[], places: Places, room: Room): void {
  const all = total(leaves, room);
  const sorted = [...busy].sort((a, b) => a - b);
  const margin = Math.min(24 / Math.max(rings(all).inner, 1), Math.PI / (2 * Math.max(1, sorted.length)));
  const arcs = sorted.map((angle, index) => {
    const next = sorted[index + 1] ?? (sorted[0] ?? 0) + FULL;
    return { from: angle + margin, length: Math.max(0, next - angle - 2 * margin) };
  });
  if (arcs.length === 0) arcs.push({ from: -Math.PI / 2, length: FULL });
  const free = arcs.reduce((sum, arc) => sum + arc.length, 0);
  // With less than a whole turn, the same leaves need a larger one.
  const { inner, rings: count } = rings(all * Math.min(TIGHTEST, FULL / Math.max(free, 0.1)));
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

/** Nodes linked to the same hubs, drawn as a column between them. */
interface Bundle {
  hubs: readonly string[];
  members: string[];
}

/**
 * Nodes with several links, all of them to nodes with more links than theirs.
 * In a column between two hubs their lines never cross; as a cluster, which is
 * what forces make of them, nearly all do.
 */
function bundlesOf(near: ReadonlyMap<string, Set<string>>): Bundle[] {
  const bundles = new Map<string, Bundle>();
  for (const [id, others] of near) {
    if (others.size < 2 || [...others].some((other) => (near.get(other)?.size ?? 0) <= others.size)) continue;
    const hubs = [...others].sort();
    const key = hubs.join("\n");
    const bundle = bundles.get(key) ?? { hubs, members: [] };
    bundle.members.push(id);
    bundles.set(key, bundle);
  }
  return [...bundles.values()];
}

/** Distance between the nodes of a column: a symbol with its name. */
const COLUMN_STEP = 38;
/** Half the length of a column. */
const columnReach = (members: readonly string[], room: Room) => (total(members, room) * COLUMN_STEP) / 2;

/** Direction from one end of the hubs to the other: a column goes across it. */
function axisOf(hubs: readonly Point[]): Point {
  let axis = { x: 1, y: 0 };
  let longest = 0;
  for (const [index, a] of hubs.entries()) {
    for (const b of hubs.slice(index + 1)) {
      const length = Math.hypot(b.x - a.x, b.y - a.y);
      if (length > longest) [longest, axis] = [length, { x: (b.x - a.x) / length, y: (b.y - a.y) / length }];
    }
  }
  return axis;
}

function placeColumn(center: Point, axis: Point, members: readonly string[], places: Places, room: Room): void {
  let along = -columnReach(members, room);
  for (const id of members) {
    const at = along + (room(id) * COLUMN_STEP) / 2;
    along += room(id) * COLUMN_STEP;
    places.set(id, { x: center.x - at * axis.y, y: center.y + at * axis.x });
  }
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

/** Half the space of a symbol with its name under it. */
const LABEL = { x: 90, y: 34 };
/** A line nearer than this to a node looks like one of its own. */
const TOUCH = 16;

/**
 * Move `ids` one by one to where their lines are clearest. `reach` is the
 * radius that a node needs free around it, for its leaves.
 */
function polish(ids: readonly string[], places: Places, links: readonly Link[], reach: (id: string) => number): void {
  const next = random(1);
  const near = neighborhood([...places.keys()], links);
  const lines = [...near].flatMap(([a, others]) => [...others].filter((b) => a < b).map((b) => [a, b] as const));
  const cost = (id: string, at: Point): number => {
    const own = near.get(id) ?? new Set<string>();
    const ends = [...own].flatMap((other) => places.get(other) ?? []);
    let sum = 0;
    for (const end of ends) sum += Math.hypot(end.x - at.x, end.y - at.y) / 250;
    for (const [other, place] of places) {
      if (other === id) continue;
      const room = reach(other);
      if (Math.abs(place.x - at.x) < LABEL.x && Math.abs(place.y - at.y) < LABEL.y) sum += 3;
      if (Math.hypot(place.x - at.x, place.y - at.y) < room + ROOM) sum += 3;
      for (const end of ends) if (end !== place && distanceToLine(place, at, end) < Math.max(TOUCH, room)) sum += 1.5;
    }
    for (const [a, b] of lines) {
      if (a === id || b === id) continue;
      const [from, to] = [places.get(a), places.get(b)];
      if (!from || !to) continue;
      if (distanceToLine(at, from, to) < TOUCH) sum += 1.5;
      for (const end of ends) if (cross(at, end, from, to)) sum += 1;
    }
    return sum;
  };
  for (const radius of [400, 250, 400, 150, 80, 40]) {
    let moved = false;
    for (const id of ids) {
      const start = places.get(id);
      if (!start) continue;
      let place: Point = start;
      let best = cost(id, place);
      if (best < 1) continue;
      for (let attempt = 0; attempt < 14; attempt += 1) {
        const [angle, distance] = [next() * FULL, Math.sqrt(next()) * radius];
        const other: Point = { x: place.x + distance * Math.cos(angle), y: place.y + distance * Math.sin(angle) };
        const now = cost(id, other);
        // A column is easier to read than a slightly better cloud.
        if (now < best - 0.5) [best, place, moved] = [now, other, true];
      }
      places.set(id, place);
    }
    if (!moved) break;
  }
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

/** Names are read across, so columns should go down: turn the drawing for that. */
function turn(bodies: readonly Body[], bundles: ReadonlyMap<string, Bundle>): void {
  const byId = new Map(bodies.map((body) => [body.id, body]));
  const axes = [...bundles].map(([, { hubs, members }]) => {
    const { x, y } = axisOf(hubs.flatMap((id) => byId.get(id) ?? []));
    return { angle: Math.atan2(y, x), weight: members.length };
  });
  let best = { angle: 0, cost: Number.POSITIVE_INFINITY };
  for (let step = 0; step < 24; step += 1) {
    const angle = (step / 24) * Math.PI;
    const cost = axes.reduce((sum, axis) => sum + axis.weight * Math.abs(Math.sin(axis.angle + angle)), 0);
    if (cost < best.cost - 1e-9) best = { angle, cost };
  }
  const [cos, sin] = [Math.cos(best.angle), Math.sin(best.angle)];
  for (const body of bodies) [body.x, body.y] = [body.x * cos - body.y * sin, body.x * sin + body.y * cos];
}

/** Nodes without links, in rows under the drawing: no line passes there. */
function placeAlone(alone: readonly string[], places: Places, room: Room): void {
  const drawn = [...places.values()];
  const left = Math.min(...drawn.map(({ x }) => x));
  const right = Math.max(...drawn.map(({ x }) => x));
  const size = Math.max(...alone.map(room));
  // Seen whole, a larger drawing is smaller, but the names that are always
  // there are not: what they need grows with it.
  const columns = 5;
  const width = Math.max(80 * size, (right - left) / (columns - 1));
  const height = Math.max(40 * size, width / 5);
  const top = Math.max(...drawn.map(({ y }) => y)) + height + ROOM;
  alone.forEach((id, index) => {
    const row = Math.floor(index / columns);
    const inRow = Math.min(columns, alone.length - row * columns);
    const x = (left + right) / 2 + ((index % columns) - (inRow - 1) / 2) * width;
    places.set(id, { x, y: top + row * height });
  });
}

/** Lay out everything. `room` and `names` say what each node needs. */
export function arrange(
  nodes: readonly string[],
  links: readonly Link[],
  room: Room = usual,
  names: Names = nameless,
): Places {
  return separate(drawAll(nodes, links, room), names);
}

/**
 * The connected core first, where nodes with the same hubs count as one, then
 * those nodes in their column and leaves around their hub.
 */
function drawAll(nodes: readonly string[], links: readonly Link[], room: Room): Places {
  const near = neighborhood(nodes, links);
  const leaves = new Map<string, string[]>();
  const core: string[] = [];
  const alone: string[] = [];
  /** By its first member, which stands for all of them in the core. */
  const bundles = new Map(bundlesOf(near).map((bundle) => [bundle.members[0] ?? "", bundle]));
  const bundled = new Set([...bundles.values()].flatMap(({ members }) => members));
  const linked = links.some(([a, b]) => a !== b);
  for (const [id, others] of near) {
    if (bundled.has(id) && !bundles.has(id)) continue;
    if (linked && others.size === 0) {
      alone.push(id);
      continue;
    }
    const [only] = others;
    // Of two nodes linked only to each other, the first one is the core.
    const hub = others.size === 1 && only && ((near.get(only)?.size ?? 0) > 1 || only < id) ? only : null;
    if (hub === null) core.push(id);
    else leaves.set(hub, [...(leaves.get(hub) ?? []), id]);
  }
  /** Part of the turn around each hub that its columns leave free. */
  const free = new Map<string, number>();
  for (const { hubs, members } of bundles.values()) {
    for (const hub of hubs) free.set(hub, (free.get(hub) ?? 1) - Math.min(0.25, members.length / 24));
  }
  const reach = (id: string) => {
    const bundle = bundles.get(id);
    if (bundle) return columnReach(bundle.members, room) * 0.7 + ROOM * room(id);
    const own = total(leaves.get(id) ?? [], room);
    return rings(own / Math.max(1 / TIGHTEST, free.get(id) ?? 1)).outer + ROOM * room(id);
  };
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
    // A column goes halfway between its two hubs, and they stay apart for it.
    const between = [...bundles].flatMap(([id, { hubs }]) => {
      const [column, a, b] = [id, ...hubs].map((other) => byId.get(other));
      return hubs.length === 2 && column && a && b ? [{ column, a, b }] : [];
    });
    const apart = ({ source, target }: { source: Body; target: Body }) => {
      const column = between.find(({ a, b }) => (a === source && b === target) || (a === target && b === source))?.column;
      return source.reach + target.reach + 10 + (column ? 2 * column.reach + 10 : 0);
    };
    const simulation = forceSimulation(bodies)
      .force(
        "link",
        forceLink<Body, { source: Body; target: Body }>(
          lines.map(([source, target]) => ({ source, target })),
        ).distance(apart),
      )
      .force("between", () => {
        for (const { column, a, b } of between) {
          column.x += ((a.x + b.x) / 2 - column.x) * 0.3;
          column.y += ((a.y + b.y) / 2 - column.y) * 0.3;
        }
      })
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
  if (bundles.size > 0) turn(best.bodies, bundles);

  const places: Places = new Map(best.bodies.map(({ id, x, y }) => [id, { x, y }]));
  for (const [id, { hubs, members }] of bundles) {
    const center = places.get(id);
    if (center) placeColumn(center, axisOf(hubs.flatMap((hub) => places.get(hub) ?? [])), members, places, room);
  }
  polish([...bundled], places, links, (id) => (leaves.has(id) ? reach(id) : 0));
  for (const [hub, ids] of leaves) {
    const center = places.get(hub);
    if (center) placeLeaves(center, ids, directions(hub, near, places), places, room);
  }
  if (alone.length > 0) placeAlone(alone, places, room);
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

/** What a crossing and a line over a node are worth, as distance. */
const CROSSED = 80;
const COVERED = 60;

/** And each node that would have to make room. */
const OCCUPIED = 60;
/** Farther than this from everything it is linked to, a node looks lost. */
const LOST = 400;

/**
 * A place near `base` with a free circle and clear lines. Near comes first: a
 * node far from what it is linked to is lost, and a crossing is not.
 */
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
      let cost = distance;
      for (const other of others) {
        const free = Math.hypot(other.x - place.x, other.y - place.y) - ROOM * other.room;
        if (free < room) cost += free < ROOM ? 1000 : OCCUPIED;
      }
      if (cost >= best.cost) continue;
      for (const end of linked) {
        cost += Math.hypot(end.x - place.x, end.y - place.y) / linked.length;
        for (const [a, b] of lines) if (cross(place, end, a, b)) cost += CROSSED;
        for (const other of others) if (other !== end && distanceToLine(other, place, end) < TOUCH) cost += COVERED;
      }
      if (cost < best.cost) best = { cost, place };
    }
  }
  return best.place;
}

/** Fewer shared nodes than this hardly tangle: they are not worth moving. */
const FEW = 3;

/** The columns that the node just opened shares with others. */
interface Column {
  /** Its hubs, without the node just opened. */
  hubs: Point[];
  members: string[];
}
const middleOf = (points: readonly Point[]): Point => ({
  x: points.reduce((sum, { x }) => sum + x, 0) / points.length,
  y: points.reduce((sum, { y }) => sum + y, 0) / points.length,
});

function placeColumns(at: Point, columns: readonly Column[], places: Places, room: Room): void {
  for (const { hubs, members } of columns) {
    placeColumn(middleOf([at, ...hubs]), axisOf([at, ...hubs]), members, places, room);
  }
}

/** Where a node fits with its leaves, `around` it, and its columns. */
function findSide(
  columns: readonly Column[],
  around: number,
  linked: readonly Point[],
  places: Places,
  links: readonly Link[],
  room: Room,
): Point {
  const largest = columns.reduce((a, b) => (b.members.length > a.members.length ? b : a));
  const base = middleOf(largest.hubs);
  const others = [...places].map(([id, place]) => ({ ...place, room: ROOM * room(id) }));
  const lines = links.flatMap(([a, b]) => {
    const [from, to] = [places.get(a), places.get(b)];
    return from && to ? [[from, to] as const] : [];
  });
  // The column goes past the leaves of both hubs: past the ring that they
  // need, not past one that ended up far away.
  const near = neighborhood([...places.keys()], links);
  const kept = largest.hubs.map((hub) => {
    const leaves = [...near].filter(([, ends]) => ends.size === 1 && places.get([...ends][0] ?? "") === hub);
    return rings(total(leaves.map(([id]) => id), room)).outer;
  });
  const leg = Math.max(columnReach(largest.members, room) * 0.8, Math.max(100, around, ...kept) + 40);
  let best = { cost: Number.POSITIVE_INFINITY, place: { x: base.x + 2 * leg, y: base.y } };
  for (const far of [1, 1.25, 1.5, 2, 2.5, 3]) {
    for (let turn = 0; turn < 32; turn += 1) {
      const angle = (turn / 32) * FULL;
      const place = { x: base.x + 2 * leg * far * Math.cos(angle), y: base.y + 2 * leg * far * Math.sin(angle) };
      const drawn: Places = new Map();
      placeColumns(place, columns, drawn, room);
      const points = [...drawn.values()];
      // Names are read across, so columns should go down.
      let cost = (far - 1) * 20 + Math.abs(Math.sin(angle)) * largest.members.length;
      for (const other of others) {
        if (Math.hypot(other.x - place.x, other.y - place.y) < around + other.room) cost += 20;
        for (const point of points) if (Math.hypot(other.x - point.x, other.y - point.y) < ROOM + other.room) cost += 3;
      }
      const added = [
        ...linked.map((end) => [place, end] as const),
        ...columns.flatMap(({ hubs, members }) =>
          members.flatMap((id) => {
            const point = drawn.get(id);
            return point ? [place, ...hubs].map((end) => [point, end] as const) : [];
          }),
        ),
      ];
      for (const [from, to] of added) {
        if (cost >= best.cost) break;
        for (const [a, b] of lines) if (cross(from, to, a, b)) cost += 1;
        for (const other of others) if (distanceToLine(other, from, to) < TOUCH && Math.hypot(other.x - to.x, other.y - to.y) > 1) cost += 1;
      }
      if (cost < best.cost) best = { cost, place };
    }
  }
  return best.place;
}

/**
 * Add nodes to a drawing. Only `focus`, the node just opened, may move, away
 * from its old neighbors to where its own fit, and those that it shares with
 * the same hubs, when they are several and their link to it is not among the
 * ones already `drawn`: they go in between. The others only make room for a
 * name or a node that would be over them. `fixed` nodes never move.
 */
export function extend(
  known: ReadonlyMap<string, Point>,
  nodes: readonly string[],
  links: readonly Link[],
  options: {
    focus?: string | null;
    fixed?: ReadonlySet<string>;
    drawn?: readonly Link[];
    room?: Room;
    names?: Names;
  } = {},
): Places {
  const { focus = null, fixed = new Set(), drawn = [], room = usual, names = nameless } = options;
  const places: Places = new Map();
  for (const id of nodes) {
    const place = known.get(id);
    if (place) places.set(id, place);
  }
  const near = neighborhood(nodes, links);
  const before = new Set(drawn.flatMap(([a, b]) => (a === focus ? [b] : b === focus ? [a] : [])));
  const shared = (focus ? bundlesOf(near) : []).flatMap(({ hubs, members }) => {
    const others = hubs.filter((id) => id !== focus);
    const free = members.filter((id) => !places.has(id) || !(fixed.has(id) || before.has(id)));
    return others.length < hubs.length && others.every((id) => places.has(id)) && free.length >= FEW
      ? [{ others, members: free }]
      : [];
  });
  const fresh = nodes.filter((id) => !places.has(id));
  /** Names and nodes make room for each other; what was there, last. */
  const apart = () =>
    separate(places, names, (id) => (fixed.has(id) ? "fixed" : known.get(id) === places.get(id) ? "placed" : "new"));
  if (fresh.length === 0 && shared.length === 0) return apart();
  if (places.size === 0) return arrange(nodes, links, room, names);

  const linesNow = () =>
    links.flatMap(([a, b]) => {
      const [from, to] = [places.get(a), places.get(b)];
      return from && to ? [[from, to] as const] : [];
    });
  const linkedTo = (id: string) => [...(near.get(id) ?? [])].flatMap((other) => places.get(other) ?? []);
  const placed = () => [...places].map(([id, place]) => ({ id, ...place, room: room(id) }));
  const settle = (id: string, around: number) => {
    places.delete(id);
    // Next to its most connected neighbor, or on the outside.
    const hub = [...(near.get(id) ?? [])]
      .filter((other) => places.has(other))
      .sort((a, b) => (near.get(b)?.size ?? 0) - (near.get(a)?.size ?? 0))[0];
    const base = (hub && places.get(hub)) || middleOf([...places.values()]);
    places.set(id, findRoom(base, around, around + 60, placed(), linkedTo(id), linesNow()));
  };

  const between = new Set(shared.flatMap(({ members }) => members));
  const own = focus ? fresh.filter((id) => id !== focus && !between.has(id) && near.get(focus)?.has(id)) : [];
  // Mostly new content is a new drawing.
  if (fresh.filter((id) => !between.has(id)).length - own.length > 40) return arrange(nodes, links, room, names);
  if (focus && near.has(focus)) {
    const around = rings(total(own, room)).outer;
    for (const id of between) places.delete(id);
    const columns = shared.map(({ others, members }) => ({ hubs: others.flatMap((id) => places.get(id) ?? []), members }));
    const at = places.get(focus);
    if (columns.length > 0 && !(at && fixed.has(focus))) {
      places.delete(focus);
      places.set(focus, findSide(columns, around, linkedTo(focus), places, links, room));
    } else {
      const crowded = at
        ? own.length > 0 &&
          placed().some((other) => other.id !== focus && Math.hypot(other.x - at.x, other.y - at.y) < around + ROOM * other.room)
        : true;
      const ends = linkedTo(focus);
      const lost = at && ends.length > 0 && ends.every((end) => Math.hypot(end.x - at.x, end.y - at.y) > LOST + around);
      if ((crowded || lost) && !fixed.has(focus)) settle(focus, around);
    }
    const center = places.get(focus);
    if (center) {
      placeColumns(center, columns, places, room);
      polish([...between], places, links, (id) => (id === focus ? around : 0));
      placeLeaves(center, own, directions(focus, near, places), places, room);
    }
  }
  // The rest, each next to something already placed when possible.
  let pending = fresh.filter((id) => !places.has(id));
  while (pending.length > 0) {
    const ready = pending.filter((id) => linkedTo(id).length > 0);
    for (const id of ready.length > 0 ? ready : pending.slice(0, 1)) settle(id, 20 * room(id));
    pending = pending.filter((id) => !places.has(id));
  }
  // Of what is new, only what is also linked elsewhere looks for a better place.
  polish(
    fresh.filter((id) => !between.has(id) && (near.get(id)?.size ?? 0) > 1),
    places,
    links,
    () => 0,
  );
  return apart();
}
