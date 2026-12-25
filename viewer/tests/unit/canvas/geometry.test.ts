import { describe, expect, it } from "vitest";
import { centered } from "../../../src/lib/canvas/geometry";

describe("geometry", () => {
  it("keeps a node in the middle of the area with all the others", () => {
    const node = { x: 90, y: 90, width: 20, height: 20 };
    expect(centered(node, [])).toEqual(node);
    expect(centered(node, [{ x: 200, y: 95, width: 50, height: 10 }, { x: 80, y: 40, width: 10, height: 10 }])).toEqual({
      x: -50, y: 40, width: 300, height: 120,
    });
  });
});
