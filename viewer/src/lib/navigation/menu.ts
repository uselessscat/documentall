import { Compass, Grid3x3, ListChecks, Table2, Waypoints } from "@lucide/svelte";
import type { Component } from "svelte";
import type { ViewName } from "./router";

export const NAVIGATION: { view: ViewName; label: string }[] = [
  { view: "explore", label: "Explore" },
  { view: "trace", label: "Traceability" },
  { view: "table", label: "Table" },
  { view: "matrix", label: "Matrix" },
  { view: "checks", label: "Checks" },
];

export const VIEW_ICONS: Record<ViewName, Component> = {
  explore: Compass,
  trace: Waypoints,
  table: Table2,
  matrix: Grid3x3,
  checks: ListChecks,
};
