import { describe, expect, it } from "vitest";
import { fadeStep } from "../../../src/lib/exploration/fade";

describe("fading", () => {
  it("fades slowly: five levels of three visits", () => {
    expect([0, 1, 3, 4, 6, 7, 9, 10, 12, 13, 99].map(fadeStep)).toEqual([0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5]);
  });
});
