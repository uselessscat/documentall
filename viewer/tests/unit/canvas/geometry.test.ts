import { describe, expect, it } from "vitest";
import { around } from "../../../src/lib/canvas/geometry";

describe("geometry", () => {
  it("frames a node in the middle of its circle, or alone when it is bigger", () => {
    const node = { x: 90, y: 90, width: 20, height: 20 };
    expect(around(node, 0)).toEqual(node);
    expect(around(node, 60)).toEqual({ x: 40, y: 40, width: 120, height: 120 });
  });
});
