import { presentKinds, type Bundle } from "./bundle";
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
export const SHAPES = ["circle", "square", "diamond", "triangle"] as const;
export const CONTAINS_COLOR = "#8b929e";

export interface NodeStyle {
  color: string;
  shape: (typeof SHAPES)[number];
}

/** Stable color and shape per kind; the pair only repeats after 36 kinds. */
export function kindStyles(bundle: Bundle): Map<string, NodeStyle> {
  return new Map(
    presentKinds(bundle).map((kind, index) => [
      kind,
      {
        color: PALETTE[index % PALETTE.length] ?? CONTAINS_COLOR,
        shape: SHAPES[index % SHAPES.length] ?? "circle",
      },
    ]),
  );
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
