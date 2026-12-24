import { describe, expect, it } from "vitest";
import { pathId } from "../../../src/lib/model/ids";
import { findStructures, holds } from "../../../src/lib/model/world";
import { AC, bundle, FR, graph, LENDING, LOAN_FILE, world } from "../support/library";

describe("world", () => {
  it("holds types, nodes, folders and files in one graph", () => {
    expect(world.contents.get(FR)).toEqual([AC, "FR-07"]);
    expect(world.contents.get(pathId("processes"))).toEqual([LENDING]);
    expect(world.contents.get(LENDING)).toEqual([LOAN_FILE, pathId("processes/lending/BOOK-RETURN.dall")]);
    // Files define nodes, and also types.
    expect(world.contents.get(LOAN_FILE)).toEqual(["BOOK-LOAN"]);
    expect(world.contents.get(pathId("types/library.dall"))).toEqual([FR]);
    expect(world.elements.get(pathId("types/library.dall"))).toMatchObject({ detail: "Functional requirement", count: 1 });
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
});
