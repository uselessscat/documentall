import { describe, expect, it } from "vitest";
import { readModel, renames } from "../../../src/lib/session/model";
import { exported, renamed } from "../support/exports";

describe("renames", () => {
  it("tells renamed nodes by their nid", () => {
    const before = readModel(exported("a"));
    const after = readModel(renamed(exported("b"), "OBL-07", "OBL-08"));
    expect([...renames(before, after)]).toEqual([["OBL-07", "OBL-08"]]);
    expect(renames(before, before).size).toBe(0);
  });
});
