// Layout by forces, none of which is a hard edge. Every link pulls as near as it
// can, those of a busy node less each, so that a link to another group does not
// break its own. Nodes repel each other, and so do groups, each one as a whole:
// more the deeper they are in each other. All is at rest when nothing else yields.

import { forceCollide, forceLink, forceManyBody, forceSimulation, forceX, forceY, type Force } from "d3-force";
import type { Point } from "./geometry";

type Link = readonly [string, string];
type Neighbors = ReadonlyMap<string, ReadonlySet<string>>;

interface Particle extends Point {
  id: string;
  vx: number;
  vy: number;
  /** Where it is held, by hand or by the pointer. */
  fx?: number | undefined;
  fy?: number | undefined;
}

/** Radius of a symbol when it is not given, and what is left free around each. */
const NODE = 8;
const GAP = 15;
/** What the spiral opens with each node, so that those of near turns do not touch. */
const OPENING = 1.25;
/** Pull of a link, shared among those of its least busy end. */
const PULL = 0.4;
/** Repulsion between any two nodes, and how far it reaches. */
const CHARGE = -120;
const REACH = 160;
/** Repulsion between groups, and from how far, in times the radii of both. */
const REPEL = 30;
const BORDER = 1.3;
/** How firmly symbols avoid covering each other. */
const BUMP = 0.4;
/** Keeps groups near each other; weak enough not to press them. */
const GRAVITY = 0.03;
/** Speed that is lost at each step. */
const FRICTION = 0.75;
/** Extra pull on what is linked to the selected node. */
const FOCUS_PULL = 0.05;
/** Below this heat nothing moves enough to be seen. */
const REST = 0.02;
const TICKS = 250;
/** How much a drawing is shaken when it grows and while a node is dragged. */
const REHEAT = 0.5;
const DRAGGED = 0.3;
/** Fastest that a node goes at each step on screen, to be followed with the eye. */
const SPEED = 40;
const GOLDEN_ANGLE = Math.PI * (3 - Math.sqrt(5));
/** Everything falls to it. */
const ORIGIN: Point = { x: 0, y: 0 };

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
 * Distance from the middle to each node of a Fermat spiral, by the room of each
 * and the share of it that is taken here.
 */
function spiral(middle: number, nodes: readonly { room: number; share: number }[]): number[] {
  let square = 0;
  return nodes.map(({ room, share }, index) => {
    square += share * (index === 0 ? middle + room : OPENING * room) ** 2;
    return Math.sqrt(square);
  });
}

/** Radius of the spiral of a node and its relations, those with the largest share first. */
function spiralRadius(middle: number, nodes: readonly { room: number; share: number }[]): number {
  const distances = spiral(middle, nodes);
  return Math.max(middle, ...nodes.map(({ room, share }, index) => (distances[index] ?? 0) + share * room));
}

interface Balls {
  /** Radius of the ball of each owner. */
  radius: ReadonlyMap<string, number>;
  /** Owner of the ball where each of the others hangs. */
  owner: ReadonlyMap<string, string>;
  /** Radius that the symbol of a node needs. */
  room: (id: string) => number;
  /** How far from each other two linked nodes start. */
  distance: (a: string, b: string) => number;
}

function ballsOf(ids: readonly string[], near: Neighbors, radii: ReadonlyMap<string, number>): Balls {
  const room = (id: string) => (radii.get(id) ?? NODE) + GAP;
  const degree = (id: string) => near.get(id)?.size ?? 0;
  // What is linked to nothing shares a ball, and so does a pair on its own.
  const alone = ids.find((id) => degree(id) === 0);
  const owner = new Map<string, string>();
  const inside = new Map<string, string[]>();
  for (const id of ids) {
    const [only = alone ?? id] = near.get(id) ?? [];
    if (degree(id) > 1 || only === id || (degree(id) === 1 && degree(only) === 1 && id < only)) {
      inside.set(id, inside.get(id) ?? []);
    } else {
      owner.set(id, only);
      inside.set(only, [...(inside.get(only) ?? []), id]);
    }
  }
  const radius = new Map<string, number>();
  const slots = new Map<string, number>();
  for (const [id, hanging] of inside) {
    // What has more relations is in its own ball: each of them gives it a share of room.
    const others = [...(near.get(id) ?? [])].filter((other) => owner.get(other) !== id);
    const nodes = [...hanging, ...others].map((other) => ({ room: room(other), share: 1 / Math.max(1, degree(other)) }));
    const distances = spiral(room(id), nodes);
    hanging.forEach((other, index) => slots.set(other, distances[index] ?? 0));
    radius.set(id, spiralRadius(room(id), nodes));
  }
  const distance = (a: string, b: string) => {
    if (owner.get(a) === b) return slots.get(a) ?? 0;
    if (owner.get(b) === a) return slots.get(b) ?? 0;
    return (radius.get(a) ?? 0) + (radius.get(b) ?? 0);
  };
  return { radius, owner, room, distance };
}

/**
 * A place to start for each node: its own, or next to what brought it, so that
 * a group grows out of the node that was opened and does not get tangled.
 */
function startingPlaces(
  ids: readonly string[],
  near: Neighbors,
  known: ReadonlyMap<string, Point>,
  { radius, owner, room, distance }: Balls,
): Map<string, Point> {
  const places = new Map<string, Point>();
  for (const id of ids) {
    const place = known.get(id);
    if (place) places.set(id, place);
  }
  const queue = [...places.keys()];
  let turn = 0;
  const put = (id: string, around: Point, away: number) => {
    const angle = turn * GOLDEN_ANGLE;
    turn += 1;
    places.set(id, { x: around.x + away * Math.cos(angle), y: around.y + away * Math.sin(angle) });
    queue.push(id);
  };
  const spread = () => {
    for (let id = queue.shift(); id !== undefined; id = queue.shift()) {
      const around = places.get(id) ?? ORIGIN;
      for (const other of near.get(id) ?? []) {
        if (!places.has(other)) put(other, around, distance(id, other));
      }
    }
  };
  spread();
  // What is linked to nothing drawn begins its own group, the busiest first.
  const degree = (id: string) => near.get(id)?.size ?? 0;
  for (const id of [...ids].sort((a, b) => degree(b) - degree(a))) {
    if (places.has(id)) continue;
    const of = owner.get(id);
    const home = of === undefined ? undefined : places.get(of);
    if (of !== undefined && home) put(id, home, distance(id, of));
    else put(id, ORIGIN, places.size === 0 ? 0 : (radius.get(id) ?? 0) + OPENING * room(id) * Math.sqrt(places.size));
    spread();
  }
  return places;
}

/** Groups push each other softly, and each one moves with all that hangs from it. */
function groupsRepel(
  hanging: ReadonlyMap<Particle, readonly Particle[]>,
  { radius }: Balls,
): Force<Particle, undefined> {
  const groups = [...hanging].map(([owner, others]) => ({
    owner,
    nodes: [owner, ...others],
    radius: radius.get(owner.id) ?? 0,
  }));
  const push = ({ owner, nodes }: (typeof groups)[number], x: number, y: number) => {
    // One that is held goes nowhere.
    if (owner.fx !== undefined) return;
    for (const node of nodes) {
      node.vx += x;
      node.vy += y;
    }
  };
  return (alpha) => {
    for (const [index, a] of groups.entries()) {
      for (const b of groups.slice(index + 1)) {
        const [dx, dy] = [b.owner.x - a.owner.x, b.owner.y - a.owner.y];
        const away = Math.hypot(dx, dy) || 1;
        const depth = 1 - away / (BORDER * (a.radius + b.radius));
        if (depth <= 0) continue;
        // The smaller one yields more.
        const force = (2 * REPEL * depth * depth * alpha) / (away * (a.nodes.length + b.nodes.length));
        push(a, -dx * force * b.nodes.length, -dy * force * b.nodes.length);
        push(b, dx * force * a.nodes.length, dy * force * a.nodes.length);
      }
    }
  };
}

/** What is linked to the selected node comes closer to it, until symbols touch. */
function focusPull(focus: Particle, neighbors: readonly Particle[], { room }: Balls): Force<Particle, undefined> {
  return (alpha) => {
    for (const node of neighbors) {
      const [dx, dy] = [focus.x - node.x, focus.y - node.y];
      const away = Math.hypot(dx, dy);
      const gap = away - room(focus.id) - room(node.id);
      if (gap <= 0) continue;
      node.vx += (dx / away) * gap * FOCUS_PULL * alpha;
      node.vy += (dy / away) * gap * FOCUS_PULL * alpha;
    }
  };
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
  balls: Balls,
  {
    fixed,
    heat,
    focus,
    onScreen = false,
  }: { fixed: ReadonlySet<string>; heat: number; focus: string | null; onScreen?: boolean },
): Forces {
  const particles = [...start].map(([id, { x, y }]): Particle => ({
    id,
    x,
    y,
    vx: 0,
    vy: 0,
    ...(fixed.has(id) ? { fx: x, fy: y } : {}),
  }));
  const byId = new Map(particles.map((particle) => [particle.id, particle]));
  const linksOf = (ends: Iterable<Link>) =>
    [...ends].flatMap(([a, b]) => {
      const [source, target] = [byId.get(a), byId.get(b)];
      return source && target ? [{ source, target }] : [];
    });
  const links = linksOf(pairs.values());
  const degree = ({ id }: Particle) => near.get(id)?.size ?? 1;
  const hanging = new Map(particles.filter(({ id }) => balls.radius.has(id)).map((owner) => [owner, [] as Particle[]]));
  for (const { source, target } of linksOf(balls.owner)) hanging.get(target)?.push(source);

  const selected = focus === null ? undefined : byId.get(focus);
  const linked = selected ? particles.filter(({ id }) => near.get(selected.id)?.has(id)) : [];
  const simulation = forceSimulation(particles)
    .force("groups", groupsRepel(hanging, balls))
    .force(
      "links",
      forceLink<Particle, (typeof links)[number]>(links)
        .distance(({ source, target }) => balls.room(source.id) + balls.room(target.id))
        .strength(({ source, target }) => PULL / Math.min(degree(source), degree(target))),
    )
    .force("focus", selected ? focusPull(selected, linked, balls) : null)
    .force("nodes", forceManyBody<Particle>().strength(CHARGE).distanceMax(REACH))
    .force("x", forceX<Particle>(ORIGIN.x).strength(GRAVITY))
    .force("y", forceY<Particle>(ORIGIN.y).strength(GRAVITY))
    .force("room", forceCollide<Particle>(({ id }) => balls.room(id)).strength(BUMP))
    .velocityDecay(FRICTION)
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

/**
 * Radius of the circle that a node takes with its relations: what has others of
 * its own only counts for its share, as when groups repel each other.
 */
export function circleOf(id: string, links: readonly Link[], radii: ReadonlyMap<string, number>): number {
  const { near } = neighborsOf([...radii.keys()], links);
  const room = (other: string) => (radii.get(other) ?? NODE) + GAP;
  const nodes = [...(near.get(id) ?? [])].map((other) => ({ room: room(other), share: 1 / (near.get(other)?.size ?? 1) }));
  return spiralRadius(room(id), nodes.sort((a, b) => b.share - a.share));
}

/** The drawing as it is, to be moved: `heat` 1 shakes it all, 0 only wakes it up. */
export function liveForces(
  places: ReadonlyMap<string, Point>,
  links: readonly Link[],
  {
    fixed = new Set<string>(),
    heat = 0,
    focus = null,
    radii = new Map<string, number>(),
  }: { fixed?: ReadonlySet<string>; heat?: number; focus?: string | null; radii?: ReadonlyMap<string, number> } = {},
): Forces {
  const ids = [...places.keys()];
  const joined = neighborsOf(ids, links);
  const balls = ballsOf(ids, joined.near, radii);
  return simulate(places, joined, balls, { fixed, heat: Math.max(DRAGGED, heat), focus, onScreen: true });
}

/**
 * Places for `ids`. Without `known` it is a new drawing. With nothing new since
 * `drawn`, only a change of focus moves things; what is `fixed` never moves.
 */
export function forceLayout(
  ids: readonly string[],
  links: readonly Link[],
  options: {
    known?: ReadonlyMap<string, Point>;
    fixed?: ReadonlySet<string>;
    drawn?: readonly Link[];
    focus?: string | null;
    previousFocus?: string | null;
    radii?: ReadonlyMap<string, number>;
  } = {},
): Map<string, Point> {
  const {
    known = new Map<string, Point>(),
    fixed = new Set<string>(),
    drawn = [],
    focus = null,
    previousFocus = null,
    radii = new Map<string, number>(),
  } = options;
  const joined = neighborsOf(ids, links);
  const balls = ballsOf(ids, joined.near, radii);
  const start = startingPlaces(ids, joined.near, known, balls);
  const old = ids.filter((id) => known.has(id)).length;
  const before = new Set(drawn.map(([a, b]) => linkKey(a, b)));
  const grows = old !== ids.length || [...joined.pairs.keys()].some((key) => !before.has(key));
  const linked = (id: string | null) => id !== null && (joined.near.get(id)?.size ?? 0) > 0;
  const refocuses = focus !== previousFocus && (linked(focus) || linked(previousFocus));
  if (!grows && !refocuses) return start;
  const held = new Set([...fixed].filter((id) => known.has(id)));
  // On an already drawn graph, the neighbors move toward the selected node.
  if (!grows && focus !== null && linked(focus)) held.add(focus);
  const heat = grows ? (old > 0 ? REHEAT : 1) : DRAGGED;
  const forces = simulate(start, joined, balls, { fixed: held, heat, focus });
  forces.advance(TICKS);
  return forces.places();
}
