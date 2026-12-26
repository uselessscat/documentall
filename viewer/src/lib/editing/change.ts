// What can be written, and what is asked of whoever writes it.

import type { Diagnostic, ModelNode } from "../model/types";

export type RawValue =
  | { kind: "string"; text: string }
  | { kind: "prose"; text: string }
  | { kind: "bare"; value: string }
  | { kind: "ref"; id: string; role?: string };

/** Hash of the node that was read: if it is another now, nothing is written. */
interface Expecting {
  expect_hash?: string;
}

export type Op =
  | ChangeOp
  | {
      op: "create";
      type: string;
      id: string;
      fields: Record<string, RawValue>;
      parent?: string;
      after?: string;
      file?: string;
    };

type ChangeOp = Expecting &
  (
    | { op: "set" | "add"; id: string; field: string; value: RawValue }
    | { op: "remove"; id: string; field: string; value?: RawValue }
    | { op: "move"; id: string; parent: string; after?: string; position?: "start" | "end" }
    | { op: "rename"; id: string; new_id: string }
    | { op: "flag"; id: string; flag: string | null }
    | { op: "delete"; id: string }
  );

/**
 * The operations with the hash of each node as the model has it. The server
 * asks for it, so that nobody overwrites what they did not see. The hash of a
 * node is only of its texts: what touches references, or deletes what the node
 * holds, needs the one of its subtree.
 */
export function guarded(ops: readonly Op[], nodes: ReadonlyMap<string, ModelNode>): Op[] {
  const wide = new Set(
    ops
      .filter(
        (op) =>
          op.op === "delete" ||
          (op.op !== "create" &&
            "field" in op &&
            (op.value?.kind === "ref" ||
              nodes.get(op.id)?.fields.some(({ key, value_kind }) => key === op.field && value_kind === "ref"))),
      )
      .map(({ id }) => id),
  );
  return ops.map((op) => {
    const node = nodes.get(op.id);
    // What this batch creates was not read.
    if (op.op === "create" || !node) return op;
    return { ...op, expect_hash: wide.has(op.id) ? node.subtree_hash : node.local_hash };
  });
}

export interface AckPreview {
  id: string;
  subtree_hash: string;
  ack: string | null;
}

/** Union of the `apply` and `ack` payloads: `ack` only fills the first three. */
export interface WriteResult {
  dry_run: boolean;
  /** Only in previews: what to confirm to write exactly this. */
  proposal_id?: string;
  changed_files: string[];
  diff: string;
  /** What refers to the changed nodes; `impact_total` also counts what is further away. */
  impact?: { id: string; kind: string; distance: number; via_field: string; mention: boolean }[];
  impact_total?: number;
  stale_acks?: AckPreview[];
  ack_needed?: AckPreview[];
}

export interface Envelope<T> {
  ok: boolean;
  version: string;
  revision: string | null;
  data: T | null;
  diagnostics: Diagnostic[];
}

/** What the person is about to write: semantic operations or acknowledgements. */
export type Change =
  | { type: "ops"; ops: Op[] }
  | { type: "ack"; targets: { id: string; at: string }[]; as_text: string[] };

/** Port to whatever applies changes. Rejections are thrown as `ApiError`. */
export interface ChangeWriter {
  /** Validate a change and write it at once, if its nodes are as it expects. */
  write(change: Change, token: string): Promise<Envelope<WriteResult>>;
  /** Validate a change over `revision`; the result can be confirmed by its `proposal_id`. */
  preview(change: Change, at: { token: string; revision: string }): Promise<Envelope<WriteResult>>;
  /** Write a previewed change. Repeating it returns the first result. */
  confirm(proposalId: string, token: string): Promise<Envelope<WriteResult>>;
}
