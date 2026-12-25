// What can be written, and what is asked of whoever writes it.

import type { Diagnostic } from "../model/types";

export type RawValue =
  | { kind: "string"; text: string }
  | { kind: "prose"; text: string }
  | { kind: "bare"; value: string }
  | { kind: "ref"; id: string; role?: string };

export type Op =
  | { op: "set" | "add"; id: string; field: string; value: RawValue }
  | { op: "remove"; id: string; field: string; value?: RawValue }
  | {
      op: "create";
      type: string;
      id: string;
      fields: Record<string, RawValue>;
      parent?: string;
      after?: string;
      file?: string;
    }
  | { op: "move"; id: string; parent: string; after?: string; position?: "start" | "end" }
  | { op: "rename"; id: string; new_id: string }
  | { op: "flag"; id: string; flag: string | null }
  | { op: "delete"; id: string };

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
  impact?: { id: string; kind: string; distance: number; via_field: string; mention: boolean }[];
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
  /** Validate a change over `revision`; the result can be confirmed by its `proposal_id`. */
  preview(change: Change, at: { token: string; revision: string }): Promise<Envelope<WriteResult>>;
  /** Write a previewed change. Repeating it returns the first result. */
  confirm(proposalId: string, token: string): Promise<Envelope<WriteResult>>;
}
