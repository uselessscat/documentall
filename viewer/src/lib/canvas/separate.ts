// Moves nodes apart until no name is over another one or over a node: the least
// that is needed, with VPSC (Dwyer, Marriott and Stuckey, "Fast node overlap
// removal"), from WebCola.

import { generateXConstraints, generateYConstraints, Rectangle } from "webcola/dist/src/rectangle";
import { Solver, Variable } from "webcola/dist/src/vpsc";
import type { Point } from "./geometry";

/** Label widths in graph units up close and screen pixels from afar. */
export type Footprint = (id: string) => { radius: number; near: number; far: number };

const GAP = 8;
/** What a node with its name takes at each side, above and below its middle. */
export function extentOf({ radius, near, far }: ReturnType<Footprint>, zoom = 1) {
  return {
    // Keep room for ordinary labels even when zoomed out so zooming
    // back in never requires moving the graph.
    side: Math.max(radius, near / 2, far / (2 * zoom)) + GAP,
    above: radius + GAP,
    below: radius + GAP + Math.max(near ? 18 : 0, far ? 16 / zoom : 0),
  };
}
/**
 * The canvas that a drawing is expected to be seen in. With a much smaller one,
 * names push nodes, the zoom goes down, and names need more: it runs away.
 */
const VIEW = { width: 800, height: 800 };

/** Too little to be seen, enough to tell two places apart. */
const APART = 1e-4;

/** How hard it is to move a node: what was already there gives way last. */
const WEIGHT = { new: 1, placed: 20, fixed: 1e6 };

/** The zoom that shows everything. Names keep their size, whatever it is. */
export function zoomOf(points: readonly Point[]): number {
  const [x, y] = [points.map((point) => point.x), points.map((point) => point.y)];
  const width = Math.max(...x) - Math.min(...x) + 150;
  const height = Math.max(...y) - Math.min(...y) + 80;
  return Math.max(0.15, Math.min(1, VIEW.width / width, VIEW.height / height));
}

export function separate(
  places: ReadonlyMap<string, Point>,
  footprint: Footprint,
  state: (id: string) => keyof typeof WEIGHT = () => "new",
): Map<string, Point> {
  const nodes = [...places].map(([id, at]) => ({ id, at, x: at.x, y: at.y, ...footprint(id), state: state(id) }));
  // A drawing that grows is seen smaller, and its names need more of it.
  for (let round = 0; round < 4 && nodes.length > 1; round += 1) {
    const zoom = zoomOf(nodes);
    const boxes = nodes.map((node, index) => {
      const { side, above, below } = extentOf(node, zoom);
      // Of two boxes in line, WebCola forgets one: no two of them are.
      const [x, y] = [node.x + index * APART, node.y + index * APART];
      return new Rectangle(x - side, x + side, y - above, y + below);
    });
    let moved = 0;
    const solve = (axis: "x" | "y") => {
      const middles = boxes.map((box) => (axis === "x" ? box.cx() : box.cy()));
      const variables = nodes.map((node, index) => new Variable(middles[index] ?? 0, WEIGHT[node.state]));
      const constraints = (axis === "x" ? generateXConstraints : generateYConstraints)(boxes, variables);
      new Solver(variables, constraints).solve();
      for (const [index, node] of nodes.entries()) {
        const [box, variable] = [boxes[index], variables[index]];
        if (!box || !variable || node.state === "fixed") continue;
        const shift = variable.position() - (middles[index] ?? 0);
        node[axis] += shift;
        moved = Math.max(moved, Math.abs(shift));
        if (axis === "x") box.setXCentre(variable.position());
        else box.setYCentre(variable.position());
      }
    };
    solve("x");
    solve("y");
    if (moved < 1) break;
  }
  // What did not move is still the same place.
  return new Map(nodes.map(({ id, at, x, y }) => [id, Math.hypot(x - at.x, y - at.y) < 0.5 ? at : { x, y }]));
}
