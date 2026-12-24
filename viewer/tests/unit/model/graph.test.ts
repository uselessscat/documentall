import { describe, expect, it } from "vitest";
import { containsKey, edgesBetween } from "../../../src/lib/model/graph";
import { bundle, graph } from "../support/library";

describe("semantic graph", () => {
  it("has one edge per containment and typed reference", () => {
    const contained = bundle.nodes.reduce((sum, node) => sum + node.children.length, 0);
    expect(graph.order).toBe(18);
    expect(graph.size).toBe(contained + bundle.relations.length);
    expect(graph.getEdgeAttribute(containsKey("FR-07", "AC-LOAN-1"), "type")).toBe("contains");
    expect(edgesBetween(graph, "OBL-07", "ADR-CARD-2")).toHaveLength(1);
  });
});
