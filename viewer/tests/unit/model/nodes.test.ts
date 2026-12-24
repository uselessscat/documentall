import { describe, expect, it } from "vitest";
import { descendants } from "../../../src/lib/model/nodes";
import { bundle, node } from "../support/library";

describe("nodes", () => {
  it("lists what a deletion takes along", () => {
    expect(descendants(bundle, node("FR-07")).map(({ id }) => id)).toEqual(["AC-LOAN-1", "AC-LOAN-2"]);
    expect(descendants(bundle, node("OBL-07"))).toEqual([]);
  });
});
