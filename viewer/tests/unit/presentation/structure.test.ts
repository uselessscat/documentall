import { describe, expect, it } from "vitest";
import { pathId } from "../../../src/lib/model/ids";
import { contentGroups, kindCounts, rulesAbout } from "../../../src/lib/presentation/structure";
import { bundle, world } from "../support/library";

describe("card of a structure", () => {
  it("says what a folder holds", () => {
    const folder = world.elements.get(pathId("processes/lending"));
    if (!folder) throw new Error("no folder");
    expect(contentGroups(world, folder)[1]?.[1]).toHaveLength(2);
    expect(kindCounts(bundle, "processes/lending")[0]).toEqual(["_std::docs::activity", 3]);
    // Not a prefix of the name: a folder.
    expect(kindCounts(bundle, "processes/lend")).toEqual([]);
    expect(rulesAbout(bundle.profile, "_std::docs::obligation").map(({ name }) => name)).toContain(
      "_std::coverage::obligation_active_covered",
    );
  });
});
