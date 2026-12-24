import type { ViewName } from "./router";

export const NAVIGATION: { view: ViewName; label: string }[] = [
  { view: "explore", label: "Explore" },
  { view: "trace", label: "Traceability" },
  { view: "table", label: "Table" },
  { view: "matrix", label: "Matrix" },
  { view: "coverage", label: "Coverage" },
];
