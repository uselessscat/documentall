// Shapes of `documentall.export`.

export interface Span {
  start: number;
  end: number;
}

export interface Manifest {
  format: string;
  profile_version: number;
  project: string;
  revision: string;
  generator: { name: string; version: string };
  counts: { files: number; nodes: number; relations: number; diagnostics: number; gaps: number; checks: number };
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
  kind: FieldType;
  /** How prose is read; absent in other types and in older exports. */
  format?: string;
  required: boolean;
  many: boolean;
  values: string[];
  targets: string[];
  roles: string[];
  acyclic: boolean;
  /** Place among the fields of its type. */
  position: number;
  origin: string;
}

/** What a `_test` of a node points to, and its state. */
export interface Evidence {
  strategy: string;
  target: string;
  kind: string;
  status: string;
  detail: string;
}

export interface TypeDef {
  label: string | null;
  components: string[];
  fields: Record<string, FieldDef>;
  children: string[];
  /** What its nodes must have, by name. */
  checks?: Record<string, CheckDef>;
  /** Strategies that the `_test` of its nodes can use. */
  tests?: string[];
  local_types: string[];
  owner: string | null;
  /** File that declares it; absent for the standard library. */
  file?: string | null;
}

/** A question of a type to each of its documents. */
export interface CheckDef {
  kind: "field" | "child" | "incoming" | "test";
  strategy: string;
  field?: string;
  child?: string;
  from?: string[];
  /** Evidence that is allowed, not asked for. */
  optional?: boolean;
  when_field?: string;
  when_value?: string[];
  severity: Severity;
  message?: string;
  /** Type that declares it. */
  origin: string;
}

export interface Profile {
  /** Files with definitions. */
  files?: string[];
  ack_limit: number;
  /** Document where reading starts ("where to begin"), when configured. */
  start?: string | null;
  reserved_fields: string[];
  flag_values: string[];
  types: Record<string, TypeDef>;
}

export type ValueKind = "string" | "bare" | "prose" | "ref";

/** A value, the same when it is read and when it is written. */
export type Value = { kind: Exclude<ValueKind, "ref">; value: string } | { kind: "ref"; id: string; role?: string };

export interface FieldValue {
  field: string;
  value: Value;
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
export type Severity = "error" | "warning";

export interface ModelNode {
  id: string;
  type: string;
  title: string | null;
  nid: string;
  hash: string;
  subtree_hash: string;
  ack: string | null;
  ack_status: AckStatus;
  needs_ack: boolean;
  flag: string | null;
  file: string;
  span: Span;
  parent: string | null;
  external?: boolean;
  children: string[];
  fields: FieldValue[];
  assets: Asset[];
  mentions: { field: string; target: string }[];
  /** Mentioned IDs that are not nodes and nobody accepted as text. Absent when there are none. */
  unresolved?: string[];
  /** Absent when the node has no `_test`. */
  tests?: Evidence[];
}

export interface Relation {
  from: string;
  from_nid: string;
  field: string;
  role: string | null;
  to: string;
  to_nid: string;
  target_type: string;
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
  operation?: { index: number; name: string } & (
    | { id: string | null }
    | { where: Partial<Record<"id" | "type" | "folder" | "parent" | "without", string[]>> }
  );
  details?: Record<string, unknown>;
}

export interface Gap {
  check: string;
  origin: string;
  kind: CheckDef["kind"];
  severity: Severity;
  source: string;
  source_type: string;
  missing: string[];
  field: string | null;
  scope: string | null;
  file: string;
  message: string;
}

/** What a check says of one document. Failed: its evidence does not support it. Unchecked: nobody looked at it. */
export interface CheckAnswer {
  node: string;
  status: "met" | "missing" | "failed" | "unchecked" | "not_applicable";
  /** State of its evidence. */
  detail?: string;
}

/** A check of a type that has documents, answered by the engine for each one. */
export interface CheckRecord {
  type: string;
  check: string;
  state: "fails" | "unchecked" | "passes" | "not_applicable";
  answers: CheckAnswer[];
}
