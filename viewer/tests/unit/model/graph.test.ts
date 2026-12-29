import { describe, expect, it } from "vitest";
import {
  buildGraph,
  containsKey,
  edgeLabel,
  edgeType,
  edgesBetween,
  isDashed,
  mentionKey,
} from "../../../src/lib/model/graph";
import { withMention } from "../support/fixtures";
import { bundle, graph } from "../support/library";

describe("semantic graph", () => {
  it("has one edge per containment and typed reference", () => {
    const contained = bundle.nodes.reduce((sum, node) => sum + node.children.length, 0);
    expect(graph.order).toBe(18);
    expect(graph.size).toBe(contained + bundle.relations.length);
    expect(graph.getEdgeAttribute(containsKey("FR-07", "AC-LOAN-1"), "type")).toBe("contains");
    expect(edgesBetween(graph, "OBL-07", "ADR-CARD-2")).toHaveLength(1);
  });

  it("adds a dashed mention edge for each named node in prose", () => {
    const mentioned = buildGraph(withMention("FR-07", "statement", "OBL-07"));
    const key = mentionKey("FR-07", "statement", "OBL-07");
    expect(mentioned.getEdgeAttribute(key, "type")).toBe("mention");
    expect(mentioned.source(key)).toBe("FR-07");
    expect(mentioned.target(key)).toBe("OBL-07");
    const attributes = mentioned.getEdgeAttributes(key);
    expect(edgeType(attributes)).toBe("mention");
    expect(edgeLabel(attributes)).toBe("mention");
    expect(isDashed(attributes)).toBe(true);
    expect(isDashed(mentioned.getEdgeAttributes(containsKey("FR-07", "AC-LOAN-1")))).toBe(false);
  });
});
