import { describe, expect, it } from "vitest";
import { pathId, typeId } from "../../../src/lib/model/ids";
import { buildWorld, findStructures, holds } from "../../../src/lib/model/world";
import { AC, bundle, FR, graph, LENDING, LOAN_FILE, world } from "../support/library";

describe("world", () => {
  it("holds types, nodes, folders and files in one graph", () => {
    expect(world.contents.get(FR)).toEqual([AC, "FR-07"]);
    expect(world.contents.get(pathId("processes"))).toEqual([LENDING]);
    expect(world.contents.get(LENDING)).toEqual([LOAN_FILE, pathId("processes/lending/BOOK-RETURN.dall")]);
    // Files define nodes, and also types.
    expect(world.contents.get(LOAN_FILE)).toEqual(["BOOK-LOAN"]);
    expect(world.contents.get(pathId("types/library.dall"))).toEqual([FR]);
    expect(world.elements.get(pathId("types/library.dall"))).toMatchObject({
      detail: "Functional requirement",
      count: 1,
    });
    expect(world.tops.folders).toContain(pathId("types"));
    expect(world.elements.get(LENDING)).toMatchObject({ layer: "folders", name: "lending", count: 8 });
    expect(world.elements.get(FR)).toMatchObject({ layer: "types", name: "Functional requirement", count: 1 });
    expect(holds(world, pathId("processes"), "BOOK-LOAN")).toBe(true);
    expect(holds(world, "BOOK-LOAN", pathId("processes"))).toBe(false);
    expect(findStructures(world, "lendi").map(({ id }) => id)).toEqual([LENDING]);
    expect(findStructures(world, "book-l").map(({ id }) => id)).toEqual([LOAN_FILE]);
    // The semantic graph has no structure in it.
    expect(graph.order).toBe(bundle.nodes.length);
  });

  it("links components and allowed children even when the types have no instances", () => {
    const kind = "library::fr";
    const base = "_std::docs::example_base";
    const child = "library::example_child";
    const fr = bundle.profile.types[kind]!;
    const types = {
      ...bundle.profile.types,
      [kind]: { ...fr, components: [base], children: ["*", kind, child] },
      [base]: { ...fr, file: null, components: [], children: [] },
      [child]: { ...fr, components: [], children: [] },
    };
    const { graph: schema, elements } = buildWorld({ ...bundle, profile: { ...bundle.profile, types } }, graph);

    expect(elements.get(typeId(base))?.count).toBe(0);
    expect(elements.get(typeId(child))?.count).toBe(0);
    const relations = schema.outEdges(FR).flatMap((key) => {
      const edge = schema.getEdgeAttributes(key);
      return edge.type === "schema" ? [[edge.field, schema.target(key)]] : [];
    });
    expect(relations).toEqual([
      ["composes", typeId(base)],
      ["child", FR],
      ["child", typeId(child)],
    ]);
    expect(schema.hasNode(typeId("*"))).toBe(false);
    expect(schema.hasDirectedEdge(FR, AC)).toBe(true);
  });
});
