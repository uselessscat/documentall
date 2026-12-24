import { describe, expect, it } from "vitest";
import { arrange, crossings, extend } from "../../../src/lib/canvas/arrange";

describe("arrangement", () => {
  const star = (hub: string, count: number) =>
    Array.from({ length: count }, (_, index) => [hub, `${hub}-${index}`] as [string, string]);
  const nodesOf = (links: [string, string][]) => [...new Set(links.flat())];
  const closest = (places: Map<string, { x: number; y: number }>) => {
    const all = [...places.values()];
    return Math.min(
      ...all.flatMap((a, index) => all.slice(index + 1).map((b) => Math.hypot(a.x - b.x, a.y - b.y))),
    );
  };

  it("draws linked stars without crossings or overlaps, always the same", () => {
    const links = [...star("a", 60), ...star("b", 30), ...star("c", 8), ["a", "b"], ["b", "c"]] as [string, string][];
    const places = arrange(nodesOf(links), links);
    expect(crossings(places, links)).toBe(0);
    expect(closest(places)).toBeGreaterThan(20);
    expect(arrange(nodesOf(links), links)).toEqual(places);
  });

  it("untangles what can be drawn flat", () => {
    const links: [string, string][] = [];
    for (let index = 0; index < 8; index += 1) {
      links.push([`o${index}`, `o${(index + 1) % 8}`], [`o${index}`, "hub"]);
    }
    expect(crossings(arrange(nodesOf(links), links), links)).toBe(0);
  });

  it("gives large nodes the space they need", () => {
    const links = star("a", 14);
    const large = arrange(nodesOf(links), links, () => 2.4);
    expect(closest(large)).toBeGreaterThan(55);
    const apart = Array.from({ length: 7 }, (_, index) => `t${index}`);
    expect(closest(arrange(apart, [], () => 2.4))).toBeGreaterThan(100);
  });

  it("makes room for new nodes without moving the others", () => {
    const first = star("a", 40);
    const before = arrange(nodesOf(first), first);
    // One of the leaves is opened and brings its own.
    const links = [...first, ...star("a-7", 30)];
    const after = extend(before, nodesOf(links), links, { focus: "a-7" });
    for (const [id, place] of before) if (id !== "a-7") expect(after.get(id)).toEqual(place);
    expect(crossings(after, links)).toBeLessThanOrEqual(2);
    expect(closest(after)).toBeGreaterThan(20);
    const held = extend(before, nodesOf(links), links, { focus: "a-7", fixed: new Set(["a-7"]) });
    expect(held.get("a-7")).toEqual(before.get("a-7"));
  });
});
