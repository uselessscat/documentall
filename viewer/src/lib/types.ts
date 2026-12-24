// Shapes of `documentall.export/v1` and of the local write API.

export interface Span {
  start: number;
  end: number;
}

export interface Manifest {
  format: string;
  export_version: number;
  profile_version: number;
  project: string;
  revision: string;
  as_of: string;
  generator: { name: string; version: string };
  counts: { files: number; nodes: number; relations: number; diagnostics: number; gaps: number };
  noncanonical_files: string[];
}

export type FieldType =
  | "string"
  | "prose"
  | "scalar"
  | "enum"
  | "date"
  | "number"
  | "bool"
  | "asset"
  | "external"
  | "ref";

export interface FieldDef {
  type: FieldType;
  required: boolean;
  many: boolean;
  values: string[];
  targets: string[];
  roles: string[];
  acyclic: boolean;
  origin: string;
}

export interface TypeDef {
  label: string | null;
  components: string[];
  fields: Record<string, FieldDef>;
  children: string[];
  local_types: string[];
  owner: string | null;
  /** File that declares it; absent for the standard library. */
  file?: string | null;
}

export interface CoverageRule {
  name: string;
  kind: string;
  source_type: string | null;
  target_type: string | null;
  when_field: string | null;
  when_value: string | null;
  child_type: string | null;
  field: string | null;
  from_types: string[];
  severity: Severity;
  message: string | null;
}

export interface Profile {
  /** Files with definitions. */
  files?: string[];
  ack_limit: number;
  reserved_fields: string[];
  flag_values: string[];
  types: Record<string, TypeDef>;
  coverage: CoverageRule[];
  inverse_roles: Record<string, string>;
}

export type ValueKind = "string" | "bare" | "prose" | "ref";

export interface FieldValue {
  key: string;
  value_kind: ValueKind;
  value: string;
  role?: string;
  span: Span;
}

export interface Asset {
  field: string;
  path: string;
  url: string;
  media_type: string;
  bytes: number | null;
}

export type AckStatus = "ok" | "stale" | "missing";
export type SourceStatus = "current" | "expired" | "no_snapshot" | "digest_changed" | "pending";
export type Severity = "error" | "warning";

export interface ModelNode {
  id: string;
  kind: string;
  title: string | null;
  nid: string;
  hash: string;
  local_hash: string;
  subtree_hash: string;
  ack: string | null;
  ack_status: AckStatus;
  needs_ack: boolean;
  flag: string | null;
  file: string;
  span: Span;
  parent: string | null;
  children: string[];
  fields: FieldValue[];
  assets: Asset[];
  mentions: { field: string; target: string }[];
  source_status: SourceStatus | null;
}

export interface Relation {
  from: string;
  from_nid: string;
  field: string;
  role: string | null;
  to: string;
  to_nid: string;
  target_kind: string;
  inverse_role: string | null;
  occurrence: number;
}

export interface Diagnostic {
  code: string;
  severity: Severity;
  message: string;
  file: string;
  line?: number;
  column?: number;
  node?: string;
  field?: string;
}

export interface Gap {
  rule: string;
  kind: string;
  severity: Severity;
  source: string;
  source_kind: string;
  missing: string[];
  field: string | null;
  scope: string | null;
  file: string;
  message: string;
}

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
