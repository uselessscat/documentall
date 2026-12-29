import { describe, expect, it } from "vitest";
import { bestConnected, reach, reachedGraph, stepLabel, visibleStart } from "../../../src/lib/exploration/tracing";
import { pathId, typeId, type Layer } from "../../../src/lib/model/ids";
import { bundle, graph, world } from "../support/library";

describe("tracing", () => {
  const nodes = { layers: new Set<Layer>(["nodes"]), closed: new Set<string>() };
  const options = { depth: 4, direction: "both" as const, wanted: null, cap: 150 };

  it("starts where something is visible", () => {
    expect(bundle.byId.has(bestConnected(bundle, graph))).toBe(true);
    expect(visibleStart(bundle, world, nodes.layers, ["FR-07"])).toBe("FR-07");
    expect(visibleStart(bundle, world, new Set<Layer>(["types"]), ["FR-07"])).toBe(typeId("library::fr"));
    expect(visibleStart(bundle, world, new Set<Layer>(["folders"]), ["FR-07"])).toBe(pathId("requirements/FR-07.dall"));
    expect(visibleStart(bundle, world, nodes.layers, ["NOPE", "OBL-07"])).toBe("OBL-07");
  });

  it("keeps the way to what the filters ask for", () => {
    const found = reach(world, nodes, "OBL-07", { ...options, wanted: new Set(["FR-07"]) });
    expect([...(found.only ?? [])]).toEqual(["FR-07"]);
    expect([...found.nearest.keys()]).toEqual(["OBL-07", "ADR-CARD-2", "FR-07"]);
    expect([found.reached, found.truncated]).toEqual([1, false]);
    expect(stepLabel(world.graph, found.nearest.get("ADR-CARD-2")!)).toBe("← satisfies");
  });

  it("says when the cap leaves something out, and skips what was closed", () => {
    const capped = reach(world, nodes, "OBL-07", { ...options, cap: 2 });
    expect([capped.nearest.size, capped.truncated]).toEqual([2, true]);
    expect(reachedGraph(world.graph, capped, 600)).toMatchObject({
      truncated: true,
      nodes: [...capped.nearest.keys()],
    });
    const closed = reach(world, { ...nodes, closed: new Set(["ADR-CARD-2"]) }, "OBL-07", options);
    expect(closed.nearest.has("FR-07")).toBe(false);
  });
});
