import { describe, expect, it } from "vitest";
import { fadeLevels, fadeStep } from "../../../src/lib/exploration/fade";

describe("fading", () => {
  it("fades slowly: five levels of three visits", () => {
    expect([0, 1, 3, 4, 6, 7, 9, 10, 12, 13, 99].map(fadeStep)).toEqual([0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5]);
  });

  it("counts the visits of every view, and shows the current one in full", () => {
    const visited = ["X", "Y", "A", "B", "C"];
    expect([...fadeLevels(visited, ["A", "C", "OLD"])]).toEqual([["X", 0], ["Y", 1], ["A", 0], ["B", 1], ["C", 2], ["OLD", 2]]);
  });
});
