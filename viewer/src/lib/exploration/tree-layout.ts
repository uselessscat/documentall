import type { Point, Size } from "../canvas/geometry";
import type { Box } from "./boxes";
import type { BoxKey } from "./explorer";

export const GAP_X = 40;
export const BOX_WIDTH = 224;
const GAP_Y = 10;

/** Sizes used until a box is measured. */
function guess(box: Box): Size {
  if (box.type === "element" && box.open) return box.size ?? { width: 544, height: 420 };
  if (box.type === "action") return { width: BOX_WIDTH, height: 34 };
  return { width: BOX_WIDTH, height: box.via ? 75 : 54 };
}

/** Columns of boxes growing to the right, each branch next to its parent. */
export function treeLayout(boxes: readonly Box[], sizes: ReadonlyMap<BoxKey, Size>): Map<BoxKey, Point & Size> {
  const children = Map.groupBy(boxes, (box) => box.parent);
  const placed = new Map<BoxKey, Point & Size>();
  function place(box: Box, x: number, y: number): number {
    const size = sizes.get(box.key) ?? guess(box);
    placed.set(box.key, { x, y, ...size });
    let bottom = y;
    for (const child of children.get(box.key) ?? []) bottom = place(child, x + size.width + GAP_X, bottom) + GAP_Y;
    return Math.max(y + size.height, bottom - GAP_Y);
  }
  let y = 0;
  for (const root of children.get("") ?? []) y = place(root, 0, y) + GAP_Y;
  return placed;
}
