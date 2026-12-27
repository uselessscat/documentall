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
 * see the circle of radius `reach` around it.
 */
export type Following = "show" | "center" | "fit";

export interface Follow {
  id: string;
  mode: Following;
  /** Grows with every visit, also when it is to the same node. */
  visit: number;
  reach?: number;
  /** Room to show next to it, when both fit. */
  beside?: number;
}

/** The square with `rect` in its middle that holds a circle of radius `reach`. */
export function around(rect: Rect, reach: number): Rect {
  const half = Math.max(reach, rect.width / 2, rect.height / 2);
  return { x: rect.x + rect.width / 2 - half, y: rect.y + rect.height / 2 - half, width: 2 * half, height: 2 * half };
}
