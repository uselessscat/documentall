import { presentKinds, type Bundle } from "./bundle";
import { FILE, FOLDER } from "./elements";
import { edgeType, type EdgeAttributes } from "./graph";

const PALETTE = [
  "#3b7dd8",
  "#d9822b",
  "#2f9e6e",
  "#c2476b",
  "#8a63d2",
  "#b8931f",
  "#2b9eb3",
  "#a0603c",
  "#6f8a2d",
];
const SHAPES = ["circle", "square", "diamond", "triangle"] as const;
export const CONTAINS_COLOR = "#8b929e";

export interface NodeStyle {
  color: string;
  shape: (typeof SHAPES)[number] | "folder" | "file";
}

/** Kinds with nodes first: a type without them does not change the others. */
function allKinds(bundle: Bundle): string[] {
  const present = presentKinds(bundle);
  const declared = Object.keys(bundle.profile.types).filter((kind) => bundle.profile.types[kind]?.file);
  return [...new Set([...present, ...declared])];
}

/** Stable color and shape per kind; the pair only repeats after 36 kinds. */
export function kindStyles(bundle: Bundle): Map<string, NodeStyle> {
  const styles = new Map<string, NodeStyle>(
    allKinds(bundle).map((kind, index) => [
      kind,
      {
        color: PALETTE[index % PALETTE.length] ?? CONTAINS_COLOR,
        shape: SHAPES[index % SHAPES.length] ?? "circle",
      },
    ]),
  );
  styles.set(FILE, { color: "#7c879b", shape: "file" });
  return styles.set(FOLDER, { color: "#7c879b", shape: "folder" });
}

export function edgeTypes(bundle: Bundle): string[] {
  const types = new Set(bundle.relations.map((relation) => relation.role ?? relation.field));
  const contains = bundle.nodes.some((node) => node.children.length > 0) ? ["contains"] : [];
  return [...contains, ...[...types].sort()];
}

export function edgeColor(types: string[], edge: EdgeAttributes): string {
  if (edge.type === "contains") return CONTAINS_COLOR;
  return PALETTE[types.indexOf(edgeType(edge)) % PALETTE.length] ?? CONTAINS_COLOR;
}

/**
 * How visible what was visited is: the current one in full, then five levels
 * shared by a few visits each. It never disappears.
 */
export const FADE = [1, 0.88, 0.76, 0.64, 0.52, 0.42] as const;
const VISITS_PER_LEVEL = 3;
/** Level of what was opened `age` visits ago. */
export const fadeStep = (age: number): number => Math.min(Math.ceil(age / VISITS_PER_LEVEL), FADE.length - 1);
/** Level of what is `depth` steps away from where a trace starts. */
export const depthStep = (depth: number): number => Math.min(depth, FADE.length - 1);
