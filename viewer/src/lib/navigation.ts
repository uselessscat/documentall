import type { ViewName } from "./router";

export const NAVIGATION: { view: ViewName; label: string }[] = [
  { view: "cards", label: "Cards" },
  { view: "list", label: "List" },
  { view: "table", label: "Table" },
  { view: "graph", label: "Graph" },
  { view: "process", label: "Processes" },
  { view: "trace", label: "Traceability" },
  { view: "matrix", label: "Matrix" },
  { view: "coverage", label: "Coverage" },
  { view: "sources", label: "Sources" },
  { view: "attention", label: "Needs attention" },
];
