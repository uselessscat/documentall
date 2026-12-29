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
  /** Room to show next to it, when both fit. */
  beside?: number;
}
