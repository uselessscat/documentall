import { describe, expect, it } from "vitest";
import { forceLayout, liveForces } from "../../../src/lib/canvas/force-layout";
import type { Point } from "../../../src/lib/canvas/geometry";

type Link = readonly [string, string];
const star = (hub: string, count: number) => Array.from({ length: count }, (_, i): Link => [hub, `${hub}-${i}`]);
const idsOf = (links: readonly Link[]) => [...new Set(links.flat())];
const at = (places: ReadonlyMap<string, Point>, id: string) => {
  const place = places.get(id);
  if (!place) throw new Error(`${id} has no place`);
  return place;
};
/** Symbols are never wider than this. */
const COVERED = 30;
const apart = (places: ReadonlyMap<string, Point>, a: string, b: string) =>
  Math.hypot(at(places, a).x - at(places, b).x, at(places, a).y - at(places, b).y);

describe("layout by forces", () => {
  const first = star("fr", 30);
  const before = forceLayout(idsOf(first), first);
  // One of the leaves is opened, in the middle of what was there.
  const links = [...first, ...star("fr-3", 25), ...star("fr-9", 15)];
  const ids = idsOf(links);

  it("finds places again when asked, also with nothing new", () => {
    const [id = ""] = idsOf(first).slice(-1);
    const known = new Map([...before, [id, { x: 900, y: 0 }]]);
    const same = { known, drawn: first };
    expect(at(forceLayout(idsOf(first), first, same), id)).toEqual({ x: 900, y: 0 });
    expect(at(forceLayout(idsOf(first), first, { ...same, shaken: true }), id).x).toBeLessThan(450);
  });

  it("gives what is opened its own space, not that of the others", () => {
    const after = forceLayout(ids, links, { known: before, drawn: first });
    const hubs = ["fr", "fr-3", "fr-9"];
    for (const [hub, leaf] of links) {
      if (hubs.includes(leaf)) continue;
      const nearest = hubs.toSorted((a, b) => apart(after, a, leaf) - apart(after, b, leaf))[0];
      expect(nearest, leaf).toBe(hub);
    }
  });

  it("puts everything near, without covering any node", () => {
    const after = forceLayout(ids, links, { known: before, drawn: first });
    const places = [...after.values()];
    for (const [index, a] of places.entries()) {
      for (const b of places.slice(index + 1)) expect(Math.hypot(a.x - b.x, a.y - b.y)).toBeGreaterThan(COVERED);
    }
    for (const [hub, leaf] of links)
      expect(apart(after, hub, leaf), leaf).toBeLessThan(leaf.startsWith("fr-") && hub === "fr" ? 400 : 180);
  });

  it("keeps nodes without links near the drawing as it grows and refocuses", () => {
    const isolated = Array.from({ length: 12 }, (_, i) => `isolated-${i}`);
    const before = forceLayout(["a", "b", ...isolated], []);
    const links = [...star("a", 30), ...star("b", 15), ["a-0", "b-0"] as const];
    const linked = idsOf(links);
    const ids = [...linked, ...isolated];
    const opened = forceLayout(ids, links, { known: before, focus: "a" });
    const refocused = forceLayout(ids, links, { known: opened, drawn: links, previousFocus: "a", focus: "b" });

    for (const places of [opened, refocused]) {
      for (const id of isolated) {
        const nearest = Math.min(...linked.map((other) => apart(places, id, other)));
        expect(nearest, id).toBeLessThan(250);
        for (const other of ids) {
          if (id !== other) expect(apart(places, id, other), `${id}, ${other}`).toBeGreaterThan(COVERED);
        }
      }
    }
    for (const id of isolated) {
      const { x, y } = at(opened, id);
      const next = at(refocused, id);
      expect(Math.hypot(next.x - x, next.y - y), id).toBeLessThan(100);
    }
  });

  it("never moves what was put by hand, nor anything when nothing is new", () => {
    const fixed = new Set(["fr", "fr-12"]);
    const after = forceLayout(ids, links, { known: before, fixed, drawn: first });
    for (const id of fixed) expect(after.get(id)).toEqual(before.get(id));
    expect(forceLayout(ids, links, { known: after, fixed, drawn: links })).toEqual(after);
    // Closing a node does not move the rest either.
    const left = ids.filter((id) => id !== "fr-9");
    const rest = links.filter((link) => !link.includes("fr-9"));
    const closed = forceLayout(left, rest, { known: after, fixed, drawn: links });
    for (const id of left) expect(closed.get(id)).toEqual(after.get(id));
  });

  it("brings together what gains a link", () => {
    const two = [...star("a", 12), ...star("b", 12)];
    const known = forceLayout(idsOf(two), two);
    const linked = [...two, ["a-0", "b-0"] as const];
    const after = forceLayout(idsOf(two), linked, { known, drawn: two });
    expect(apart(after, "a-0", "b-0")).toBeLessThan(apart(known, "a-0", "b-0"));
  });

  it("is rearranged without piling up nor trembling", () => {
    // Groups linked to each other, with nodes that hang from several.
    const hubs = Array.from({ length: 8 }, (_, i) => `h${i}`);
    const crossed = hubs.flatMap((hub, i): Link[] => [
      ...star(hub, 9),
      [hub, `h${(i + 1) % 8}`],
      [hub, `h${(i + 3) % 8}`],
      [hub, `shared-${i}`],
      [`h${(i + 2) % 8}`, `shared-${i}`],
    ]);
    for (const graph of [links, crossed]) {
      const drawn = forceLayout(idsOf(graph), graph);
      const forces = liveForces(drawn, graph, { heat: 0.5 });
      let [before, steps] = [drawn, new Map<string, Point>()];
      let [moves, reversals, nearest] = [0, 0, Infinity];
      for (let going = true; going;) {
        going = forces.advance(1);
        const now = forces.places();
        const all = [...now.values()];
        for (const [index, a] of all.entries()) {
          for (const b of all.slice(index + 1)) nearest = Math.min(nearest, Math.hypot(a.x - b.x, a.y - b.y));
        }
        const next = new Map(
          [...now].map(([id, { x, y }]) => [id, { x: x - at(before, id).x, y: y - at(before, id).y }]),
        );
        for (const [id, step] of next) {
          const last = steps.get(id);
          if (!last || Math.hypot(step.x, step.y) < 1) continue;
          moves += 1;
          if (step.x * last.x + step.y * last.y < 0) reversals += 1;
        }
        [before, steps] = [now, next];
      }
      // Symbols are 16 wide: they never cover each other, not even on the way.
      expect(nearest).toBeGreaterThan(16);
      expect(reversals).toBeLessThanOrEqual(0.02 * moves);
    }
  });

  it("leaves what two groups share between them, also while one is dragged", () => {
    const shared = ["s-0", "s-1", "s-2"];
    const groups = [
      ...star("a", 24),
      ...star("b", 12),
      ...shared.flatMap((id): Link[] => [
        ["a", id],
        ["b", id],
      ]),
    ];
    const drawn = forceLayout(idsOf(groups), groups);
    const between = (places: ReadonlyMap<string, Point>) => {
      for (const id of shared) {
        expect(apart(places, "a", id) + apart(places, "b", id), id).toBeLessThan(1.5 * apart(places, "a", "b"));
      }
    };
    between(drawn);
    const forces = liveForces(drawn, groups);
    const { x, y } = at(drawn, "a");
    for (let step = 1; step <= 40; step += 1) {
      forces.hold("a", { x: x + 5 * step, y: y + 3 * step });
      forces.advance(2);
    }
    forces.advance(60);
    between(forces.places());
  });

  it("draws the same thing the same way", () => {
    expect(forceLayout(ids, links)).toEqual(forceLayout(ids, links));
  });

  describe("while a node is dragged", () => {
    const groups = [...star("a", 20), ...star("b", 20), ["a", "b"] as const];
    const places = forceLayout(idsOf(groups), groups);
    const leaves = (hub: string) => Array.from({ length: 20 }, (_, i) => `${hub}-${i}`);
    const farthest = (now: ReadonlyMap<string, Point>, hub: string) =>
      Math.max(...leaves(hub).map((id) => apart(now, hub, id)));
    /** Take `a` over `b`, as a pointer does. */
    function dragOver(fixed?: ReadonlySet<string>) {
      const forces = liveForces(places, groups, fixed ? { fixed } : {});
      const [from, to] = [at(places, "a"), at(places, "b")];
      for (let step = 39; step >= 0; step -= 1) {
        const left = step / 40;
        forces.hold("a", { x: to.x + (from.x - to.x) * left, y: to.y + (from.y - to.y) * left });
        expect(forces.advance(2)).toBe(true);
      }
      return { forces, to };
    }

    it("takes its group along and pushes the others away, before it is dropped", () => {
      const { forces, to } = dragOver();
      // Groups yield little by little, with the pointer still down.
      forces.advance(60);
      const now = forces.places();
      expect(now.get("a")).toEqual(to);
      expect(farthest(now, "a")).toBeLessThan(1.5 * farthest(places, "a"));
      expect(Math.hypot(at(now, "b").x - to.x, at(now, "b").y - to.y)).toBeGreaterThan(80);
    });

    it("leaves it where it was dropped, and the rest comes to rest without covering any node", () => {
      const { forces, to } = dragOver();
      forces.release();
      let frames = 0;
      while (forces.advance(2)) expect((frames += 1)).toBeLessThan(200);
      const end = forces.places();
      expect(end.get("a")).toEqual(to);
      const all = [...end.values()];
      for (const [index, a] of all.entries()) {
        for (const b of all.slice(index + 1)) {
          expect(Math.hypot(a.x - b.x, a.y - b.y)).toBeGreaterThan(COVERED);
        }
      }
    });

    it("does not move what was put by hand before", () => {
      const { forces } = dragOver(new Set(["b"]));
      expect(forces.places().get("b")).toEqual(places.get("b"));
    });

    it("comes to rest with groups as round as they were while moving", () => {
      const drawn = forceLayout(idsOf(groups), groups);
      /** Height over width of what hangs from each hub. */
      const shapes = (now: ReadonlyMap<string, Point>) =>
        ["a", "b"].map((hub) => {
          const reach = (axis: "x" | "y") =>
            Math.hypot(...leaves(hub).map((id) => at(now, id)[axis] - at(now, hub)[axis]));
          return reach("y") / reach("x");
        });
      // A group is a little flat on the side of its neighbor, whichever that is.
      const round = (now: ReadonlyMap<string, Point>) => {
        for (const shape of shapes(now)) {
          expect(shape).toBeGreaterThan(0.5);
          expect(shape).toBeLessThan(2);
        }
      };
      round(drawn);
      // Rearranged, and after dropping a node.
      for (const heat of [1, 0]) {
        const forces = liveForces(drawn, groups, { heat });
        if (heat === 0) {
          for (let step = 1; step <= 30; step += 1) {
            forces.hold("a", { x: at(drawn, "a").x - 20 * step, y: at(drawn, "a").y });
            forces.advance(2);
          }
          forces.release();
        }
        while (forces.advance(2));
        round(forces.places());
      }
    });
  });
});
