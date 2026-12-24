import { describe, expect, it } from "vitest";
import { exploreBoxes } from "../../../src/lib/exploration/boxes";
import { EMPTY, topIds, visit } from "../../../src/lib/exploration/explorer";
import { treeLayout } from "../../../src/lib/exploration/tree-layout";
import { world } from "../support/library";

describe("tree layout", () => {
  it("never overlaps boxes, whatever their size", () => {
    const boxes = exploreBoxes(
      world,
      visit(visit(EMPTY, world, "t:library::fr"), world, "FR-07"),
      topIds(world, EMPTY.layers),
    );
    const sizes = new Map([["t:library::fr/n:FR-07", { width: 510, height: 700 }]]);
    const rects = [...treeLayout(boxes, sizes).values()];
    for (const [index, a] of rects.entries()) {
      for (const b of rects.slice(index + 1)) {
        const apart = a.x + a.width <= b.x || b.x + b.width <= a.x || a.y + a.height <= b.y || b.y + b.height <= a.y;
        expect(apart).toBe(true);
      }
    }
  });
});
