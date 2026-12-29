// How the graph is drawn on the GPU: what Sigma needs to know of our symbols.

import { layerBorder } from "@sigma/node-border";
import { extremityArrow, layerDashed, pathCurved, pathLine, pathLoop } from "sigma/rendering";
import type { Attributes } from "graphology-types";
import type { PrimitivesDeclaration, SigmaOptions } from "sigma/types";
import { parseColor } from "sigma/utils";

export interface NodeLook extends Attributes {
  x: number;
  y: number;
  size: number;
  /** From 0 to 1, how visible it is. */
  strength: number;
  shape: string;
  /** Of its outline, as faint as it is, and in full. */
  color: string;
  full: string;
  ink: string;
  /** Something else is highlighted. */
  dimmed: boolean;
  name: string;
  /** Its name is read from afar. */
  first: boolean;
  layer: "nodes" | "litNodes" | "focus";
}
export interface EdgeLook extends Attributes {
  color: string;
  size: number;
  opacity: number;
  /** What is seen between its dashes: with its own color, it is a solid line. */
  gap: string;
  layer: "lines" | "litLines";
}
export interface Theme {
  surface: string;
  text: string;
  font: string;
}

/** `color` as faint as `strength` says, by getting near the one behind it. */
export function faded(color: string, surface: string, strength: number): string {
  if (strength === 1) return color;
  const [a, b] = [parseColor(color), parseColor(surface)];
  const mix = (from: number, to: number) => Math.round(from * strength + to * (1 - strength));
  return `rgb(${mix(a.r, b.r)}, ${mix(a.g, b.g)}, ${mix(a.b, b.b)})`;
}

/**
 * The icons of Lucide that the legend and the boxes show, in their own units:
 * 24 on each side, from the middle and with y upwards. `outline` is how far a
 * point is from the outer side of the stroke, negative inside.
 */
const UNITS = 12;
const STROKE = 2;
const ICONS = {
  circle: "return length(p) - 11.0;",
  square: "return icon_box(p, vec2(0.0), vec2(10.0), 3.0);",
  diamond: "return icon_box(vec2(p.x + p.y, p.y - p.x) * 0.7071, vec2(0.0), vec2(8.785), 3.41);",
  triangle: `
  // Around the triangle that joins the middles of its three round corners.
  vec2 side = vec2(8.0, -14.0);
  vec2 q = vec2(abs(p.x), p.y - 7.0);
  vec2 a = q - side * clamp(dot(q, side) / dot(side, side), 0.0, 1.0);
  vec2 b = q - side * vec2(clamp(q.x / side.x, 0.0, 1.0), 1.0);
  vec2 d = min(vec2(dot(a, a), q.x * side.y - q.y * side.x), vec2(dot(b, b), q.y - side.y));
  return -sqrt(d.x) * sign(d.y) - 3.0;`,
  folder: `
  float body = icon_box(p, vec2(0.0, -1.0), vec2(11.0, 8.0), 3.0);
  float tab = icon_box(p, vec2(-4.0, 2.0), vec2(7.0, 8.0), 3.0);
  float slope = dot(p - vec2(-2.4, 8.1), vec2(0.829, 0.559)) - 1.0;
  return min(body, icon_both(tab, slope, 1.0));`,
  file: `
  float sheet = icon_box(p, vec2(0.0), vec2(9.0, 11.0), 3.0);
  float corner = (p.x + p.y - 12.0) * 0.7071 - 1.0;
  // Its fold is a stroke within: as near to the outside as the outline is.
  vec2 fold = vec2(max(2.0 - p.x, 0.0), max(4.0 - p.y, 0.0));
  float line = p.x > 2.0 && p.y > 4.0 ? min(p.x - 2.0, p.y - 4.0) : length(fold);
  return max(icon_both(sheet, corner, 1.0), -line - 1.0);`,
};
const HELPERS = `
#ifndef ICON_HELPERS
#define ICON_HELPERS
float icon_box(vec2 p, vec2 center, vec2 half_, float round_) {
  vec2 q = abs(p - center) - half_ + round_;
  return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - round_;
}
float icon_both(float a, float b, float round_) {
  return min(max(a, b), -round_) + length(max(vec2(a, b) + round_, 0.0));
}
#endif`;
const icons = Object.entries(ICONS).map(([name, outline]) => ({
  name,
  glsl: `${HELPERS}
float icon_${name}(vec2 p) {
  ${outline}
}
float sdf_${name}(vec2 uv, float size) {
  float unit = size / ${UNITS.toFixed(1)};
  return icon_${name}(uv / unit) * unit;
}`,
}));

/** From below: lines, nodes, lines of the highlighted path, its nodes, the selected one, the one under the pointer. */
const LAYERS = ["lines", "nodes", "litLines", "litNodes", "focus", "pointed"] as const;

export function graphOptions({ surface, text }: Theme) {
  const primitives = {
    depthLayers: LAYERS,
    nodes: {
      shapes: icons,
      variables: { outline: { type: "color", default: text } },
      layers: [
        layerBorder({
          borders: [
            { size: STROKE / UNITS, color: { attribute: "outline" }, mode: "relative" },
            { size: 0, color: surface, fill: true },
          ],
        }),
      ],
    },
    edges: {
      paths: [pathLine(), pathCurved(), pathLoop()],
      extremities: [extremityArrow({ lengthRatio: 4.5, widthRatio: 6, margin: 1 })],
      variables: { gap: { type: "color", default: "#00000000" } },
      layers: [
        layerDashed({
          dashSize: { value: 4, mode: "relative" },
          gapSize: { value: 8 / 3, mode: "relative" },
          gapColor: { attribute: "gap" },
          solidExtremities: "head",
        }),
      ],
      defaultHead: "arrow",
    },
  } as const satisfies PrimitivesDeclaration;
  const options: SigmaOptions<NodeLook, EdgeLook, Attributes, object, object, object, typeof primitives> = {
    primitives,
    styles: {
      nodes: {
        x: { attribute: "x" },
        y: { attribute: "y" },
        size: { attribute: "size" },
        shape: { attribute: "shape" },
        // However faint it is, the one under the pointer is seen in full. All of
        // this is declared, without functions: Sigma knows then what depends on
        // the pointer, and does not look at every node when something moves.
        outline: { whenState: "isHovered", then: { attribute: "full" }, else: { attribute: "color" } },
        depth: { whenState: "isHovered", then: "pointed", else: { attribute: "layer" } },
        cursor: "pointer",
      },
      edges: {
        color: { attribute: "color" },
        size: { attribute: "size" },
        opacity: { attribute: "opacity" },
        gap: { attribute: "gap" },
        head: "arrow",
        path: "line",
        selfLoopPath: "loop",
        parallelPath: "curved",
        depth: { attribute: "layer" },
        cursor: "pointer",
      },
    },
    settings: {
      // A unit of the drawing is a pixel at zoom 1, and sizes grow with it.
      autoRescale: false,
      itemSizesReference: "positions",
      zoomToSizeRatioFunction: (ratio) => ratio,
      enableNodeDrag: true,
      enableEdgeEvents: true,
      enableCameraRotation: false,
      // Two quick clicks open two nodes: none of them is half of something else.
      doubleClickTimeout: 0,
      doubleClickZoomingRatio: 1,
      // They have a canvas of their own, with the font and the halo of the page.
      renderLabels: false,
      // Thinner, they are lost when the whole graph is in sight.
      minEdgeThickness: 1,
      minNodeSize: 1.5,
    },
  };
  return options;
}
