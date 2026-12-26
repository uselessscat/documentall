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

  it("puts nodes with the same hubs between them, without crossings", () => {
    const shared = Array.from({ length: 30 }, (_, index) => [["a", `s${index}`], ["b", `s${index}`]] as [string, string][]);
    const links = [...star("a", 20), ...star("b", 12), ...shared.flat(), ["a", "b"]] as [string, string][];
    const places = arrange(nodesOf(links), links);
    expect(crossings(places, links)).toBe(0);
    expect(closest(places)).toBeGreaterThan(20);
    expect(arrange(nodesOf(links), links)).toEqual(places);
  });

  it("keeps nodes without links out of the drawing", () => {
    const links = star("a", 14);
    const places = arrange([...nodesOf(links), "x", "y", "z"], links);
    const lowest = Math.max(...nodesOf(links).map((id) => places.get(id)?.y ?? Number.NaN));
    for (const id of ["x", "y", "z"]) expect(places.get(id)?.y).toBeGreaterThan(lowest);
    expect(closest(places)).toBeGreaterThan(20);
  });

  it("gives large nodes the space they need", () => {
    const links = star("a", 14);
    const large = arrange(nodesOf(links), links, () => 2.4);
    expect(closest(large)).toBeGreaterThan(55);
    const apart = Array.from({ length: 7 }, (_, index) => `t${index}`);
    expect(closest(arrange(apart, [], () => 2.4))).toBeGreaterThan(100);
  });

  it("keeps close-up labels apart on expansion and rearrangement", () => {
    const links = star("a", 16);
    const ids = nodesOf(links);
    const footprint = () => ({ radius: 10, near: 140, far: 0 });
    const origin = { x: 0, y: 0 };
    const expanded = extend(new Map([["a", origin]]), ids, links, {
      focus: "a", fixed: new Set(["a"]), footprint,
    });
    expect(expanded.get("a")).toBe(origin);
    for (const places of [expanded, arrange(ids, links, undefined, footprint)]) {
      const points = [...places.values()];
      for (const [index, a] of points.entries()) {
        for (const b of points.slice(index + 1)) {
          expect(Math.abs(a.x - b.x) >= 150 || Math.abs(a.y - b.y) >= 48).toBe(true);
        }
      }
    }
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

  it("brings what the opened node shares between it and the other hub", () => {
    const first = star("a", 40);
    const before = arrange(nodesOf(first), first);
    // The opened leaf is also linked to twenty of the others.
    const shared = Array.from({ length: 20 }, (_, index) => `a-${index + 10}`);
    const links = [...first, ...star("a-7", 5), ...shared.map((id) => ["a-7", id] as [string, string])];
    const pinned = "a-12";
    const options = { focus: "a-7", fixed: new Set([pinned]), drawn: first };
    const after = extend(before, nodesOf(links), links, options);
    const moved = [...before.keys()].filter((id) => after.get(id) !== before.get(id));
    expect(new Set(moved)).toEqual(new Set(["a-7", ...shared.filter((id) => id !== pinned)]));
    // The one placed by hand keeps its place, whatever its lines cross.
    expect(crossings(after, links.filter((ends) => !ends.includes(pinned)))).toBeLessThanOrEqual(2);
    expect(closest(after)).toBeGreaterThan(20);
    // For a couple of them nothing else moves.
    const few = [...first, ["a-7", "a-10"], ["a-7", "a-11"], ["a-7", "new"]] as [string, string][];
    const still = extend(before, nodesOf(few), few, options);
    for (const id of ["a-10", "a-11"]) expect(still.get(id)).toEqual(before.get(id));
    // Coming back to it changes nothing.
    expect(extend(after, nodesOf(links), links, { ...options, drawn: links })).toEqual(after);
  });

  it("opens a node near what it is linked to, however crowded that is", () => {
    // A mesh around the hub, that any line to the outside would cross.
    const first = [...star("a", 30), ...Array.from({ length: 30 }, (_, index) => [`a-${index}`, `a-${(index + 1) % 30}`])] as [string, string][];
    const before = arrange(nodesOf(first), first);
    const links = [...first, ...star("a-7", 8)] as [string, string][];
    const after = extend(before, nodesOf(links), links, { focus: "a-7", drawn: first });
    const [opened, nearest] = [after.get("a-7"), ["a", "a-6", "a-8"].map((id) => after.get(id))];
    const far = nearest.map((place) => Math.hypot((place?.x ?? 0) - (opened?.x ?? 0), (place?.y ?? 0) - (opened?.y ?? 0)));
    expect(Math.min(...far)).toBeLessThan(500);
  });
});
