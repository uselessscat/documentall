export interface Point {
  x: number;
  y: number;
}
export interface Size {
  width: number;
  height: number;
}
export interface Rect extends Point, Size {}

/**
 * What the camera does when a node is visited: `show` moves only as far as
 * needed to see it, `center` puts it in the middle, and `fit` also zooms, to
 * see everything in `around`.
 */
export type Following = "show" | "center" | "fit";

export interface Follow {
  id: string;
  mode: Following;
  /** Grows with every visit, also when it is to the same node. */
  visit: number;
  around?: readonly string[];
  /** Room to show next to it, when both fit. */
  beside?: number;
}

/** The smallest area with `rect` in its middle and all of `others` inside. */
export function centered(rect: Rect, others: readonly Rect[]): Rect {
  const middle = { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 };
  const reach = [rect, ...others].map(({ x, y, width, height }) => ({
    x: Math.max(middle.x - x, x + width - middle.x),
    y: Math.max(middle.y - y, y + height - middle.y),
  }));
  const [x, y] = [Math.max(...reach.map((far) => far.x)), Math.max(...reach.map((far) => far.y))];
  return { x: middle.x - x, y: middle.y - y, width: 2 * x, height: 2 * y };
}
