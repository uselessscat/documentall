import type { ViewName } from "./router";

export const NAVIGATION: { view: ViewName; label: string }[] = [
  { view: "explore", label: "Explore" },
  { view: "table", label: "Table" },
  { view: "trace", label: "Traceability" },
  { view: "matrix", label: "Matrix" },
  { view: "coverage", label: "Coverage" },
];
