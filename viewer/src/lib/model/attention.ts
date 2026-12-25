import type { Bundle } from "./bundle";
import type { Diagnostic, ModelNode } from "./types";

/** Why a node needs somebody to look at it. A state of nodes, not a screen. */
export const REASONS = [
  "flagged",
  "outdated ack",
  "never acknowledged",
  "unmet check",
  "diagnostic",
] as const;
export type Reason = (typeof REASONS)[number];

export interface Attention {
  byNode: Map<string, Reason[]>;
  counts: Map<Reason, number>;
  /** Findings that belong to no node. */
  diagnostics: Diagnostic[];
  files: string[];
  total: number;
}

const cache = new WeakMap<Bundle["nodes"], Attention>();

export function attention(bundle: Bundle): Attention {
  const known = cache.get(bundle.nodes);
  if (known) return known;
  const gaps = new Set(bundle.gaps.map((gap) => gap.source));
  // Diagnostics that only restate one of the other reasons.
  const restated = ({ code, node }: Diagnostic) =>
    code === "W-ACK-MISSING" ||
    code === "W-REF-STALE" ||
    code.includes("-CHECK-") ||
    // Evidence of a document that does not support it: its check fails.
    (code.startsWith("W-TEST-") && !!node && gaps.has(node));
  const reasons = (node: ModelNode): Reason[] => {
    const own = bundle.diagnosticsByNode.get(node.id) ?? [];
    const checks: Record<Reason, boolean> = {
      flagged: node.flag !== null,
      "outdated ack": node.ack_status === "stale",
      "never acknowledged": node.ack_status === "missing",
      "unmet check": gaps.has(node.id),
      diagnostic: own.some((item) => !restated(item)),
    };
    return REASONS.filter((reason) => checks[reason]);
  };
  const byNode = new Map<string, Reason[]>();
  const counts = new Map<Reason, number>();
  for (const node of bundle.nodes) {
    const found = reasons(node);
    if (found.length > 0) byNode.set(node.id, found);
    for (const reason of found) counts.set(reason, (counts.get(reason) ?? 0) + 1);
  }
  const diagnostics = bundle.diagnostics.filter(
    (item) => !restated(item) && !(item.node && bundle.byId.has(item.node)),
  );
  const files = bundle.manifest.noncanonical_files;
  const total = byNode.size + diagnostics.length + files.length;
  const result = { byNode, counts, diagnostics, files, total };
  cache.set(bundle.nodes, result);
  return result;
}
