import { describe, expect, it } from "vitest";
import { EMPTY, visit } from "../../../src/lib/exploration/explorer";
import { shownGraph } from "../../../src/lib/exploration/surroundings";
import { pathId } from "../../../src/lib/model/ids";
import { buildGraph } from "../../../src/lib/model/graph";
import { buildWorld } from "../../../src/lib/model/world";
import { applyFilters, filtersFromParams, shownIds } from "../../../src/lib/search/filters";
import { createSearch } from "../../../src/lib/search/search";
import { withMention } from "../support/fixtures";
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
    // Without surroundings, only what the boxes list is there.
    expect(shownGraph(world, two, boxesOf(two), 100, "listed").nodes).not.toContain("OBL-07");
    const folded = { ...two, folded: new Set(["FR-07"]) };
    expect(shownGraph(world, folded, boxesOf(folded), 100).nodes).not.toContain("AC-LOAN-1");
    expect(shownGraph(world, two, boxesOf(two), 3)).toMatchObject({ truncated: true });
    // Also what was opened counts, the most recent first.
    expect(shownGraph(world, two, boxesOf(two), 2)).toMatchObject({ nodes: ["ADR-CARD-2", "FR-07"], truncated: true });
  });

  it("draws references and mentions among filtered context, and not without a filter", () => {
    const mentioned = withMention("FR-07", "statement", "OBL-07");
    const mentionedWorld = buildWorld(mentioned, buildGraph(mentioned));
    const filters = filtersFromParams(new URLSearchParams("q=FR-07"));
    const matches = applyFilters(mentioned, createSearch(mentioned), filters);
    const ids = shownIds(mentionedWorld, filters, matches, EMPTY.layers);
    const graphOf = (scope: "full" | "listed" | "filtered") =>
      shownGraph(mentionedWorld, EMPTY, boxesOf(EMPTY, ids), 100, scope);
    const ends = (scope: "full" | "listed" | "filtered") =>
      graphOf(scope).edges.map(
        (key) => [mentionedWorld.graph.source(key), mentionedWorld.graph.target(key)] as string[],
      );
    expect(ends("filtered")).toEqual(
      expect.arrayContaining([
        ["FR-07", "BOOK-LOAN"],
        ["FR-07", "OBL-07"],
      ]),
    );
    expect(ends("listed")).not.toContainEqual(["FR-07", "BOOK-LOAN"]);
    expect(ends("listed")).not.toContainEqual(["FR-07", "OBL-07"]);
    expect(ends("full")).not.toContainEqual(["FR-07", "BOOK-LOAN"]);
    expect(ends("full")).not.toContainEqual(["FR-07", "OBL-07"]);
  });
});
