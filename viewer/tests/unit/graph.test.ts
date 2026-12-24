import { describe, expect, it } from "vitest";
import { parseExport } from "../../src/lib/bundle";
import { buildGraph, containsKey, edgesBetween, neighborhood, pathTo, selectGraph, trace } from "../../src/lib/graph";
import { computeLayout } from "../../src/lib/layout";
import { createSearch } from "../../src/lib/search";
import { bank, largeExport } from "./fixtures";

const CAPS = { nodes: 400, edges: 1200 };
const all = { accepts: () => true };

describe("semantic graph", () => {
  const bundle = bank();
  const graph = buildGraph(bundle);

  it("has one edge per containment and typed reference", () => {
    const contained = bundle.nodes.reduce((sum, node) => sum + node.children.length, 0);
    expect(graph.order).toBe(18);
    expect(graph.size).toBe(contained + bundle.relations.length);
    expect(graph.getEdgeAttribute(containsKey("FR-14", "AC-FR-14-1"), "type")).toBe("contains");
    expect(edgesBetween(graph, "OBL-12", "ADR.PRIV-2")).toHaveLength(1);
  });

  it("limits neighborhoods by hops and caps", () => {
    const near = neighborhood(graph, "FR-14", 1, CAPS);
    expect([...near.nodes].sort()).toEqual(["AC-FR-14-1", "AC-FR-14-2", "ADR.PRIV-2", "BP.AD.PR-3", "FR-14"]);
    const capped = neighborhood(graph, "FR-14", 2, { nodes: 3, edges: 10 });
    expect(capped.nodes).toHaveLength(3);
    expect(capped.truncated).toBe(true);
    expect(neighborhood(graph, "NOPE", 1, CAPS).nodes).toEqual([]);
  });

  it("filters edges by type and minimum degree", () => {
    const ids = bundle.nodes.map((node) => node.id);
    const options = { edgeTypes: new Set(["follows"]), minDegree: 1, caps: CAPS };
    const selection = selectGraph(graph, ids, options);
    expect(selection.edges).toHaveLength(2);
    expect(selection.nodes).toHaveLength(3);
  });

  it("traces the shortest path and honors direction and depth", () => {
    const steps = trace(graph, "OBL-12", { ...all, depth: 4, direction: "both" });
    expect(pathTo(steps, "FR-14").map((step) => step.id)).toEqual(["OBL-12", "ADR.PRIV-2", "FR-14"]);
    expect(pathTo(steps, "NOPE")).toEqual([]);
    expect(trace(graph, "OBL-12", { ...all, depth: 4, direction: "out" }).size).toBe(1);
    expect(trace(graph, "OBL-12", { ...all, depth: 1, direction: "in" }).has("FR-14")).toBe(false);
    const only = trace(graph, "OBL-12", { depth: 4, direction: "both", accepts: () => false });
    expect([...only.keys()]).toEqual(["OBL-12"]);
  });

  it("lays out deterministically", () => {
    const input = { nodes: ["a", "b", "c"], edges: [[0, 1]] as [number, number][] };
    expect(computeLayout(input)).toEqual(computeLayout(input));
  });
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
  const selection = selectGraph(graph, bundle.nodes.map((node) => node.id), {
    edgeTypes: null,
    minDegree: 0,
    caps: CAPS,
  });
  trace(graph, "P-0", { ...all, depth: 6, direction: "both" });
  const done = performance.now();
  expect(found.length).toBeGreaterThan(0);
  expect(selection.nodes).toHaveLength(400);
  expect(selection.truncated).toBe(true);
  console.log(`load ${Math.round(loaded - start)} ms, queries ${Math.round(done - loaded)} ms`);
  // Wide margins for shared runners; they catch quadratic behavior.
  expect(loaded - start).toBeLessThan(5000);
  expect(done - loaded).toBeLessThan(1000);
});
