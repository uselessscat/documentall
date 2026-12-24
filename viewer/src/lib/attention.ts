import type { Bundle } from "./bundle";
import type { Diagnostic, Gap, ModelNode } from "./types";

export interface Attention {
  flagged: ModelNode[];
  stale: ModelNode[];
  missing: ModelNode[];
  sources: ModelNode[];
  gaps: Gap[];
  /** Diagnostics not already represented by one of the other groups. */
  diagnostics: Diagnostic[];
  files: string[];
  total: number;
}

export function attention(bundle: Bundle): Attention {
  const flagged = bundle.nodes.filter((node) => node.flag !== null);
  const stale = bundle.nodes.filter((node) => node.ack_status === "stale");
  const missing = bundle.nodes.filter((node) => node.ack_status === "missing");
  const sources = bundle.nodes.filter(
    (node) => node.source_status !== null && node.source_status !== "current",
  );
  const diagnostics = bundle.diagnostics.filter(
    ({ code }) =>
      code !== "W-ACK-MISSING" &&
      code !== "W-REF-STALE" &&
      !code.includes("COVERAGE") &&
      !/^[EW]-SOURCE-/.test(code),
  );
  const files = bundle.manifest.noncanonical_files;
  const groups = [flagged, stale, missing, sources, bundle.gaps, diagnostics, files];
  return {
    flagged,
    stale,
    missing,
    sources,
    gaps: bundle.gaps,
    diagnostics,
    files,
    total: groups.reduce((sum, group) => sum + group.length, 0),
  };
}
