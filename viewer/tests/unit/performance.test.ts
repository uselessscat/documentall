import { describe, expect, it } from "vitest";
import { parseExport } from "../../src/lib/model/bundle";
import { connections } from "../../src/lib/model/connections";
import { buildGraph } from "../../src/lib/model/graph";
import { trace } from "../../src/lib/model/trace";
import { buildWorld } from "../../src/lib/model/world";
import { createSearch } from "../../src/lib/search/search";
import { largeExport } from "./support/fixtures";

const all = { accepts: () => true };

describe("performance", () => {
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
});
