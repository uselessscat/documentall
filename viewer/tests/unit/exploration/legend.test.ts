import { describe, expect, it } from "vitest";
import { highlightOf, NOTHING } from "../../../src/lib/exploration/legend";
import { FR, world } from "../support/library";

const { graph } = world;
const everything = { nodes: graph.nodes(), edges: graph.edges() };
const chosen = (kinds: string[], relations: string[] = []) => ({
  kinds: new Set(kinds),
  relations: new Set(relations),
});
const kindOf = (id: string) => graph.getNodeAttribute(id, "kind");

describe("legend", () => {
  it("highlights the nodes of a kind, without lines", () => {
    const { nodes, edges } = highlightOf(graph, everything, chosen([kindOf("FR-07")]))!;
    expect(nodes).toContain("FR-07");
    expect([...nodes].every((id) => kindOf(id) === kindOf("FR-07"))).toBe(true);
    expect(edges.size).toBe(0);
  });

  it("highlights the lines of a relation with what they join", () => {
    const { nodes, edges } = highlightOf(graph, everything, chosen([], ["satisfies"]))!;
    expect(edges.size).toBeGreaterThan(0);
    expect(nodes).toEqual(new Set([...edges].flatMap((key) => graph.extremities(key))));
  });

  it("adds up what is chosen, and dims nothing when none of it is on screen", () => {
    const both = highlightOf(graph, everything, chosen([kindOf("FR-07")], ["satisfies"]))!;
    expect(both.nodes).toContain("FR-07");
    expect(both.nodes).toContain("OBL-07");
    expect(highlightOf(graph, everything, NOTHING)).toBeNull();
    expect(highlightOf(graph, { nodes: [FR], edges: [] }, chosen(["gone"], ["satisfies"]))).toBeNull();
  });
});
