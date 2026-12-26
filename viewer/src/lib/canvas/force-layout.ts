// Layout by forces, as force-graph does it: links pull like springs and nodes
// repel each other, so what is linked to the same node ends up as a group.
// What is drawn keeps its place as a starting point, but everything is free to
// move: a group that opens or is dragged pushes the others away.

import { forceCollide, forceLink, forceManyBody, forceSimulation, type Force } from "d3-force";
import type { Point } from "./geometry";

type Link = readonly [string, string];
type Neighbors = ReadonlyMap<string, ReadonlySet<string>>;

interface Particle extends Point {
  id: string;
  vx: number;
  vy: number;
  degree: number;
  /** Where it is held, by hand or by the pointer. */
  fx?: number | undefined;
  fy?: number | undefined;
}

/**
 * Every node is the same small circle, whatever it holds and whatever its name:
 * names are drawn where they fit, so that everything is near.
 */
const NODE = 18;
/** Repulsion between any two nodes, and how far it reaches. */
const CHARGE = -200;
const REACH = 500;
/** Length of a link, and what it gains with the links of its ends. */
const LINK = 30;
const BUSY = 2;
/** Keeps groups near each other; weak enough not to press them. */
const GRAVITY = 0.08;
/** Neighbors that make a node the middle of a group of its own. */
const HUB = 4;
/** Below this heat nothing moves enough to be seen. */
const REST = 0.02;
const TICKS = 200;
/** Heat below which nodes no longer pass over each other. */
const UNTANGLED = 0.4;
/** How much a drawing is shaken when it grows and while a node is dragged. */
const REHEAT = 0.5;
const DRAGGED = 0.3;
/** Fastest that a node goes at each step on screen, to be followed with the eye. */
const SPEED = 40;
const GOLDEN_ANGLE = Math.PI * (3 - Math.sqrt(5));

const linkKey = (a: string, b: string) => (a < b ? `${a}\n${b}` : `${b}\n${a}`);

function neighborsOf(ids: readonly string[], links: readonly Link[]): { near: Neighbors; pairs: Map<string, Link> } {
  const near = new Map(ids.map((id) => [id, new Set<string>()]));
  const pairs = new Map<string, Link>();
  for (const [a, b] of links) {
    const [ofA, ofB] = [near.get(a), near.get(b)];
    if (a === b || !ofA || !ofB) continue;
    ofA.add(b);
    ofB.add(a);
    pairs.set(linkKey(a, b), [a, b]);
  }
  return { near, pairs };
}

/**
 * A place to start for each node: its own, or next to what brought it, so that
 * a group grows out of the node that was opened and does not get tangled.
 */
function startingPlaces(
  ids: readonly string[],
  near: Neighbors,
  known: ReadonlyMap<string, Point>,
  middle: Point,
): Map<string, Point> {
  const places = new Map<string, Point>();
  for (const id of ids) {
    const place = known.get(id);
    if (place) places.set(id, place);
  }
  const queue = [...places.keys()];
  let turn = 0;
  const put = (id: string, around: Point, distance: number) => {
    const angle = turn * GOLDEN_ANGLE;
    turn += 1;
    places.set(id, { x: around.x + distance * Math.cos(angle), y: around.y + distance * Math.sin(angle) });
    queue.push(id);
  };
  const spread = () => {
    for (let id = queue.shift(); id !== undefined; id = queue.shift()) {
      const around = places.get(id) ?? middle;
      let count = 0;
      for (const other of near.get(id) ?? []) {
        if (places.has(other)) continue;
        put(other, around, 6 * Math.sqrt(count + 0.5));
        count += 1;
      }
    }
  };
  spread();
  // What is linked to nothing drawn begins its own group, the busiest first.
  const degree = (id: string) => near.get(id)?.size ?? 0;
  for (const id of [...ids].sort((a, b) => degree(b) - degree(a))) {
    if (places.has(id)) continue;
    put(id, middle, 2 * NODE * Math.sqrt(places.size));
    spread();
  }
  return places;
}

/** Each busy node with what hangs from it; the rest, alone. */
function groupsOf(particles: readonly Particle[], near: Neighbors): Particle[][] {
  const degree = (id: string) => near.get(id)?.size ?? 0;
  const groups = new Map<string, Particle[]>();
  for (const particle of particles) {
    const { id } = particle;
    const busiest = [...(near.get(id) ?? [])].reduce((best, other) => (degree(other) > degree(best) ? other : best), id);
    const group = degree(id) >= HUB ? id : busiest;
    groups.set(group, [...(groups.get(group) ?? []), particle]);
  }
  return [...groups.values()];
}

/** A group falls as one body, which keeps its shape; one that is held does not. */
function groupGravity(groups: readonly Particle[][], middle: Point): Force<Particle, undefined> {
  return (alpha) => {
    for (const group of groups) {
      if (group.some(({ fx }) => fx !== undefined)) continue;
      const mean = (axis: "x" | "y") => group.reduce((sum, particle) => sum + particle[axis], 0) / group.length;
      const [dx, dy] = [(middle.x - mean("x")) * GRAVITY * alpha, (middle.y - mean("y")) * GRAVITY * alpha];
      for (const particle of group) {
        particle.vx += dx;
        particle.vy += dy;
      }
    }
  };
}

/** Nodes do not cover each other, once groups are untangled: before, they have to pass. */
function roomForNodes(): Force<Particle, undefined> {
  const collide = forceCollide<Particle>(NODE).iterations(2);
  const force: Force<Particle, undefined> = (alpha) => {
    collide.strength(Math.min(1, Math.max(0, (UNTANGLED - alpha) / (UNTANGLED - DRAGGED))));
    collide(alpha);
  };
  force.initialize = (nodes, random) => collide.initialize?.(nodes, random);
  return force;
}

function speedLimit(particles: readonly Particle[]): Force<Particle, undefined> {
  return () => {
    for (const particle of particles) {
      const excess = Math.hypot(particle.vx, particle.vy) / SPEED;
      if (excess <= 1) continue;
      particle.vx /= excess;
      particle.vy /= excess;
    }
  };
}

/** A drawing whose nodes react to each other while one is dragged. */
export interface Forces {
  /** Keep a node where the pointer is: its group follows, the others make way. */
  hold: (id: string, at: Point) => void;
  /** The pointer let it go: it stays there, and the rest calms down. */
  release: () => void;
  /** Go some steps further; false once all is at rest. */
  advance: (ticks: number) => boolean;
  /** Where everything is now. */
  places: () => Map<string, Point>;
}

function simulate(
  start: ReadonlyMap<string, Point>,
  { near, pairs }: ReturnType<typeof neighborsOf>,
  fixed: ReadonlySet<string>,
  middle: Point,
  heat: number,
  onScreen = false,
): Forces {
  const particles = [...start].map(([id, { x, y }]): Particle => ({
    id,
    x,
    y,
    vx: 0,
    vy: 0,
    degree: near.get(id)?.size ?? 0,
    ...(fixed.has(id) ? { fx: x, fy: y } : {}),
  }));
  const byId = new Map(particles.map((particle) => [particle.id, particle]));
  const links = [...pairs.values()].flatMap(([a, b]) => {
    const [source, target] = [byId.get(a), byId.get(b)];
    return source && target ? [{ source, target }] : [];
  });
  const simulation = forceSimulation(particles)
    .force(
      "links",
      // Around a busy node there is more to make room for.
      forceLink<Particle, (typeof links)[number]>(links).distance(
        ({ source, target }) => LINK + BUSY * (Math.sqrt(source.degree) + Math.sqrt(target.degree)),
      ),
    )
    .force("charge", forceManyBody<Particle>().strength(CHARGE).distanceMax(REACH))
    .force("gravity", groupGravity(groupsOf(particles, near), middle))
    .force("room", roomForNodes())
    .alpha(heat)
    .alphaMin(REST)
    .alphaDecay(1 - Math.pow(REST / heat, 1 / TICKS))
    .stop();
  // The last one: it limits what the others add up to.
  if (onScreen) simulation.force("speed", speedLimit(particles));
  return {
    hold(id, { x, y }) {
      const particle = byId.get(id);
      if (!particle) return;
      Object.assign(particle, { x, y, fx: x, fy: y });
      simulation.alphaTarget(DRAGGED).alpha(Math.max(DRAGGED, simulation.alpha()));
    },
    release: () => void simulation.alphaTarget(0),
    advance(ticks) {
      simulation.tick(ticks);
      return simulation.alphaTarget() > 0 || simulation.alpha() > REST;
    },
    places: () => new Map(particles.map(({ id, x, y }) => [id, { x, y }])),
  };
}

function middleOf(points: readonly Point[]): Point {
  const mean = (axis: "x" | "y") => points.reduce((sum, point) => sum + point[axis], 0) / Math.max(1, points.length);
  return { x: mean("x"), y: mean("y") };
}

/** The drawing as it is, to be moved: `heat` 1 shakes it all, 0 only wakes it up. */
export function liveForces(
  places: ReadonlyMap<string, Point>,
  links: readonly Link[],
  { fixed = new Set<string>(), heat = 0 }: { fixed?: ReadonlySet<string>; heat?: number } = {},
): Forces {
  const joined = neighborsOf([...places.keys()], links);
  return simulate(places, joined, fixed, middleOf([...places.values()]), Math.max(DRAGGED, heat), true);
}

/**
 * Places for `ids`. Without `known` it is a new drawing. With nothing new since
 * `drawn`, all stays; what is `fixed` was put by hand and never moves.
 */
export function forceLayout(
  ids: readonly string[],
  links: readonly Link[],
  options: {
    known?: ReadonlyMap<string, Point>;
    fixed?: ReadonlySet<string>;
    drawn?: readonly Link[];
  } = {},
): Map<string, Point> {
  const { known = new Map<string, Point>(), fixed = new Set<string>(), drawn = [] } = options;
  const joined = neighborsOf(ids, links);
  const old = ids.flatMap((id) => known.get(id) ?? []);
  const middle = middleOf(old);
  const start = startingPlaces(ids, joined.near, known, middle);
  const before = new Set(drawn.map(([a, b]) => linkKey(a, b)));
  if (old.length === ids.length && [...joined.pairs.keys()].every((key) => before.has(key))) {
    return start;
  }
  const held = new Set([...fixed].filter((id) => known.has(id)));
  const forces = simulate(start, joined, held, middle, old.length > 0 ? REHEAT : 1);
  forces.advance(TICKS);
  return forces.places();
}
