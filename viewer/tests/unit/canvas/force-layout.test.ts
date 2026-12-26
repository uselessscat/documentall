import { describe, expect, it } from "vitest";
import { forceLayout, liveForces } from "../../../src/lib/canvas/force-layout";
import type { Point } from "../../../src/lib/canvas/geometry";

type Link = readonly [string, string];
const footprint = () => ({ radius: 10, near: 80, far: 0 });
const star = (hub: string, count: number) => Array.from({ length: count }, (_, i): Link => [hub, `${hub}-${i}`]);
const idsOf = (links: readonly Link[]) => [...new Set(links.flat())];
const at = (places: ReadonlyMap<string, Point>, id: string) => {
  const place = places.get(id);
  if (!place) throw new Error(`${id} has no place`);
  return place;
};
const apart = (places: ReadonlyMap<string, Point>, a: string, b: string) =>
  Math.hypot(at(places, a).x - at(places, b).x, at(places, a).y - at(places, b).y);

describe("layout by forces", () => {
  const first = star("fr", 30);
  const before = forceLayout(idsOf(first), first, footprint);
  // One of the leaves is opened, in the middle of what was there.
  const links = [...first, ...star("fr-3", 25), ...star("fr-9", 15)];
  const ids = idsOf(links);

  it("gives what is opened its own space, not that of the others", () => {
    const after = forceLayout(ids, links, footprint, { known: before, drawn: first });
    const hubs = ["fr", "fr-3", "fr-9"];
    for (const [hub, leaf] of links) {
      if (hubs.includes(leaf)) continue;
      const nearest = hubs.toSorted((a, b) => apart(after, a, leaf) - apart(after, b, leaf))[0];
      expect(nearest, leaf).toBe(hub);
    }
  });

  it("leaves no name over another one", () => {
    const places = [...forceLayout(ids, links, footprint, { known: before, drawn: first }).values()];
    for (const [index, a] of places.entries()) {
      for (const b of places.slice(index + 1)) {
        expect(Math.abs(a.x - b.x) >= 95 || Math.abs(a.y - b.y) >= 48).toBe(true);
      }
    }
  });

  it("never moves what was put by hand, nor anything when nothing is new", () => {
    const fixed = new Set(["fr", "fr-12"]);
    const after = forceLayout(ids, links, footprint, { known: before, fixed, drawn: first });
    for (const id of fixed) expect(after.get(id)).toEqual(before.get(id));
    expect(forceLayout(ids, links, footprint, { known: after, fixed, drawn: links })).toEqual(after);
    // Closing a node does not move the rest either.
    const left = ids.filter((id) => id !== "fr-9");
    const rest = links.filter((link) => !link.includes("fr-9"));
    const closed = forceLayout(left, rest, footprint, { known: after, fixed, drawn: links });
    for (const id of left) expect(closed.get(id)).toEqual(after.get(id));
  });

  it("brings together what gains a link", () => {
    const two = [...star("a", 12), ...star("b", 12)];
    const known = forceLayout(idsOf(two), two, footprint);
    const linked = [...two, ["a-0", "b-0"] as const];
    const after = forceLayout(idsOf(two), linked, footprint, { known, drawn: two });
    expect(apart(after, "a-0", "b-0")).toBeLessThan(apart(known, "a-0", "b-0"));
  });

  it("draws the same thing the same way", () => {
    expect(forceLayout(ids, links, footprint)).toEqual(forceLayout(ids, links, footprint));
  });

  describe("while a node is dragged", () => {
    const groups = [...star("a", 20), ...star("b", 20), ["a", "b"] as const];
    const places = forceLayout(idsOf(groups), groups, footprint);
    const leaves = (hub: string) => Array.from({ length: 20 }, (_, i) => `${hub}-${i}`);
    const farthest = (now: ReadonlyMap<string, Point>, hub: string) => Math.max(...leaves(hub).map((id) => apart(now, hub, id)));
    /** Take `a` over `b`, as a pointer does. */
    function dragOver(fixed?: ReadonlySet<string>) {
      const forces = liveForces(places, groups, footprint, fixed ? { fixed } : {});
      const [from, to] = [at(places, "a"), at(places, "b")];
      for (let step = 1; step <= 40; step += 1) {
        const part = step / 40;
        forces.hold("a", { x: from.x + (to.x - from.x) * part, y: from.y + (to.y - from.y) * part });
        expect(forces.advance(2)).toBe(true);
      }
      return { forces, to };
    }

    it("takes its group along and pushes the others away, before it is dropped", () => {
      const { forces, to } = dragOver();
      const now = forces.places();
      expect(now.get("a")).toEqual(to);
      expect(farthest(now, "a")).toBeLessThan(1.3 * farthest(places, "a"));
      expect(Math.hypot(at(now, "b").x - to.x, at(now, "b").y - to.y)).toBeGreaterThan(150);
    });

    it("leaves it where it was dropped, and the rest comes to rest with room for names", () => {
      const { forces, to } = dragOver();
      forces.release();
      let frames = 0;
      while (forces.advance(2)) expect((frames += 1)).toBeLessThan(200);
      const end = forces.settled();
      expect(end.get("a")).toEqual(to);
      const all = [...end.values()];
      for (const [index, a] of all.entries()) {
        for (const b of all.slice(index + 1)) {
          expect(Math.abs(a.x - b.x) >= 95 || Math.abs(a.y - b.y) >= 48).toBe(true);
        }
      }
    });

    it("does not move what was put by hand before", () => {
      const { forces } = dragOver(new Set(["b"]));
      expect(forces.places().get("b")).toEqual(places.get("b"));
    });
  });
});
