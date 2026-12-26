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
    for (const [hub, leaf] of links) expect(apart(after, hub, leaf), leaf).toBeLessThan(leaf.startsWith("fr-") && hub === "fr" ? 400 : 180);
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

  it("draws the same thing the same way", () => {
    expect(forceLayout(ids, links)).toEqual(forceLayout(ids, links));
  });

  describe("while a node is dragged", () => {
    const groups = [...star("a", 20), ...star("b", 20), ["a", "b"] as const];
    const places = forceLayout(idsOf(groups), groups);
    const leaves = (hub: string) => Array.from({ length: 20 }, (_, i) => `${hub}-${i}`);
    const farthest = (now: ReadonlyMap<string, Point>, hub: string) => Math.max(...leaves(hub).map((id) => apart(now, hub, id)));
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
          expect(shape).toBeGreaterThan(0.7);
          expect(shape).toBeLessThan(1.4);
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
