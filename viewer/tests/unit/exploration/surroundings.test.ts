import { describe, expect, it } from "vitest";
import { visit } from "../../../src/lib/exploration/explorer";
import { shownGraph } from "../../../src/lib/exploration/surroundings";
import { pathId } from "../../../src/lib/model/ids";
import { boxesOf, FR, start, world } from "../support/library";

describe("graph next to the boxes", () => {
  it("shows what was opened aged, with the neighbors of unfolded ones, and capped", () => {
    const two = visit(start, world, "ADR-CARD-2");
    const shown = shownGraph(world, two, boxesOf(two), 100);
    expect([...shown.ages]).toEqual([
      ["ADR-CARD-2", 0],
      ["FR-07", 1],
      [FR, 2],
    ]);
    // Neighbors do not age with the element that brought them.
    expect(shown.nodes).toEqual(expect.arrayContaining(["OBL-07", "AC-LOAN-1", pathId("requirements/FR-07.dall")]));
    // Without surroundings, as with a filter, only what the boxes list is there.
    expect(shownGraph(world, two, boxesOf(two), 100, false).nodes).not.toContain("OBL-07");
    const folded = { ...two, folded: new Set(["FR-07"]) };
    expect(shownGraph(world, folded, boxesOf(folded), 100).nodes).not.toContain("AC-LOAN-1");
    expect(shownGraph(world, two, boxesOf(two), 3)).toMatchObject({ truncated: true });
    // Also what was opened counts, the most recent first.
    expect(shownGraph(world, two, boxesOf(two), 2)).toMatchObject({ nodes: ["ADR-CARD-2", "FR-07"], truncated: true });
  });
});
