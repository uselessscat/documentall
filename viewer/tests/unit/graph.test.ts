import { describe, expect, it } from "vitest";
import { parseExport } from "../../src/lib/bundle";
import { connections } from "../../src/lib/connections";
import { exploreBoxes, traceBoxes } from "../../src/lib/boxes";
import { buildWorld } from "../../src/lib/elements";
import { EMPTY, topIds, visit } from "../../src/lib/explorer";
import { applyFilters, facets, filtersFromParams } from "../../src/lib/filters";
import { buildGraph, containsKey, edgesBetween, pathTo, trace } from "../../src/lib/graph";
import { arrange, crossings, extend } from "../../src/lib/arrange";
import { treeLayout } from "../../src/lib/layout";
import { createSearch } from "../../src/lib/search";
import { library, largeExport } from "./fixtures";

const all = { accepts: () => true };

describe("semantic graph", () => {
  const bundle = library();
  const graph = buildGraph(bundle);

  it("has one edge per containment and typed reference", () => {
    const contained = bundle.nodes.reduce((sum, node) => sum + node.children.length, 0);
    expect(graph.order).toBe(18);
    expect(graph.size).toBe(contained + bundle.relations.length);
    expect(graph.getEdgeAttribute(containsKey("FR-07", "AC-LOAN-1"), "type")).toBe("contains");
    expect(edgesBetween(graph, "OBL-07", "ADR-CARD-2")).toHaveLength(1);
  });

  it("traces the shortest path and honors direction and depth", () => {
    const steps = trace(graph, "OBL-07", { ...all, depth: 4, direction: "both" });
    expect(pathTo(steps, "FR-07").map((step) => step.id)).toEqual(["OBL-07", "ADR-CARD-2", "FR-07"]);
    expect(pathTo(steps, "NOPE")).toEqual([]);
    expect(trace(graph, "OBL-07", { ...all, depth: 4, direction: "out" }).size).toBe(1);
    expect(trace(graph, "OBL-07", { ...all, depth: 1, direction: "in" }).has("FR-07")).toBe(false);
    const only = trace(graph, "OBL-07", { depth: 4, direction: "both", accepts: () => false });
    expect([...only.keys()]).toEqual(["OBL-07"]);
  });

});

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

describe("boxes", () => {
  const bundle = library();
  const graph = buildGraph(bundle);
  const world = buildWorld(bundle, graph);

  it("hangs each traced node from the one that led to it", () => {
    const steps = trace(graph, "OBL-07", { ...all, depth: 3, direction: "both" });
    const path = new Set(["OBL-07", "ADR-CARD-2", "FR-07"]);
    const boxes = traceBoxes(steps, visit(EMPTY, world, "FR-07"), { path, via: (step) => step.id });
    expect(boxes).toHaveLength(steps.size);
    expect(boxes.find((box) => box.type === "element" && box.id === "FR-07")).toMatchObject({
      key: "n:OBL-07/n:ADR-CARD-2/n:FR-07",
      open: true,
      current: true,
      lit: true,
      fade: 0,
    });
    // Without a path, what is further away is fainter.
    const plain = traceBoxes(steps, EMPTY, { path: new Set(), via: () => "" });
    for (const box of plain) if (box.type === "element") expect(box.fade).toBe(steps.get(box.id)?.depth);
    // A filter leaves what it asks for next to the start.
    const only = traceBoxes(steps, EMPTY, { path: new Set(), via: () => "", only: new Set(["FR-07"]) });
    expect(only.map((box) => box.key)).toEqual(["n:OBL-07", "n:FR-07"]);
  });

  it("never overlaps boxes, whatever their size", () => {
    const boxes = exploreBoxes(
      world,
      visit(visit(EMPTY, world, "t:library::fr"), world, "FR-07"),
      topIds(world, EMPTY.layers),
    );
    const sizes = new Map([["t:library::fr/n:FR-07", { width: 510, height: 700 }]]);
    const rects = [...treeLayout(boxes, sizes).values()];
    for (const [index, a] of rects.entries()) {
      for (const b of rects.slice(index + 1)) {
        const apart = a.x + a.width <= b.x || b.x + b.width <= a.x || a.y + a.height <= b.y || b.y + b.height <= a.y;
        expect(apart).toBe(true);
      }
    }
  });
});

it("filters only by what every model has", () => {
  const bundle = library();
  expect(facets(bundle).map((facet) => facet.key).filter((key) => key.startsWith("f."))).toEqual([]);
  const params = new URLSearchParams("kind=library::fr&f.status=nope&from=X");
  const filters = filtersFromParams(params);
  expect(Object.keys(filters.values)).toEqual(["kind"]);
  expect(applyFilters(bundle, createSearch(bundle), filters).map((node) => node.id)).toEqual(["FR-07"]);
});

it("handles 4,400 nodes and 8,400 relations interactively", () => {
  const start = performance.now();
  const bundle = parseExport(largeExport());
  const graph = buildGraph(bundle);
  const search = createSearch(bundle);
  const loaded = performance.now();
  expect(graph.order).toBe(4400);
  expect(graph.size).toBe(8400);

  const found = search("step 12");
  buildWorld(bundle, graph);
  connections(bundle, graph);
  trace(graph, "P-0", { ...all, depth: 6, direction: "both" });
  const done = performance.now();
  expect(found.length).toBeGreaterThan(0);
  console.log(`load ${Math.round(loaded - start)} ms, queries ${Math.round(done - loaded)} ms`);
  // Wide margins for shared runners; they catch quadratic behavior.
  expect(loaded - start).toBeLessThan(5000);
  expect(done - loaded).toBeLessThan(1000);
});
