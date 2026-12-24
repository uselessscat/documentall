import type { Diagnostic, Gap, Manifest, ModelNode, Profile, Relation } from "./types";

export const SUPPORTED_EXPORT_VERSION = 1;

export interface Mention {
  from: string;
  field: string;
}

/** Immutable, indexed view of one export. Every screen derives from it. */
export interface Bundle {
  manifest: Manifest;
  profile: Profile;
  nodes: ModelNode[];
  byId: Map<string, ModelNode>;
  relations: Relation[];
  outgoing: Map<string, Relation[]>;
  incoming: Map<string, Relation[]>;
  mentionedBy: Map<string, Mention[]>;
  diagnostics: Diagnostic[];
  diagnosticsByNode: Map<string, Diagnostic[]>;
  gaps: Gap[];
}

export class ExportError extends Error {}

function push<K, V>(map: Map<K, V[]>, key: K, value: V): void {
  const list = map.get(key);
  if (list) list.push(value);
  else map.set(key, [value]);
}

export function parseExport(text: string): Bundle {
  let manifest: Manifest | undefined;
  let profile: Profile | undefined;
  const nodes: ModelNode[] = [];
  const relations: Relation[] = [];
  const diagnostics: Diagnostic[] = [];
  const gaps: Gap[] = [];

  for (const [index, line] of text.split("\n").entries()) {
    if (line.trim() === "") continue;
    let record: { record?: unknown };
    try {
      record = JSON.parse(line);
    } catch {
      throw new ExportError(`Line ${index + 1} of the export is not valid JSON.`);
    }
    if (!manifest) {
      manifest = record as unknown as Manifest;
      if (record.record !== "manifest" || manifest.format !== "documentall.export") {
        throw new ExportError("This is not a documentall export: it must start with a manifest record.");
      }
      if (manifest.export_version !== SUPPORTED_EXPORT_VERSION) {
        throw new ExportError(
          `Export version ${manifest.export_version} is not supported by this viewer ` +
            `(expected ${SUPPORTED_EXPORT_VERSION}). Use the viewer of the dall version that created it.`,
        );
      }
      continue;
    }
    switch (record.record) {
      case "profile":
        profile = record as unknown as Profile;
        break;
      case "node":
        nodes.push(record as unknown as ModelNode);
        break;
      case "relation":
        relations.push(record as unknown as Relation);
        break;
      case "diagnostic":
        diagnostics.push(record as unknown as Diagnostic);
        break;
      case "gap":
        gaps.push(record as unknown as Gap);
        break;
      // Unknown records are additive changes within the same major version.
    }
  }
  if (!manifest) throw new ExportError("The export is empty.");
  if (!profile) throw new ExportError("The export has no profile record.");

  const byId = new Map(nodes.map((node) => [node.id, node]));
  const outgoing = new Map<string, Relation[]>();
  const incoming = new Map<string, Relation[]>();
  for (const relation of relations) {
    push(outgoing, relation.from, relation);
    push(incoming, relation.to, relation);
  }
  const mentionedBy = new Map<string, Mention[]>();
  for (const node of nodes) {
    for (const mention of node.mentions) {
      if (mention.target !== node.id) {
        push(mentionedBy, mention.target, { from: node.id, field: mention.field });
      }
    }
  }
  const diagnosticsByNode = new Map<string, Diagnostic[]>();
  for (const diagnostic of diagnostics) {
    if (diagnostic.node) push(diagnosticsByNode, diagnostic.node, diagnostic);
  }
  return {
    manifest,
    profile,
    nodes,
    byId,
    relations,
    outgoing,
    incoming,
    mentionedBy,
    diagnostics,
    diagnosticsByNode,
    gaps,
  };
}

export function shortKind(kind: string): string {
  return kind.split("::").at(-1) ?? kind;
}

/** Own label, else the one of the type it is composed from, else its short name. */
export function kindLabel(profile: Profile, kind: string): string {
  const type = profile.types[kind];
  if (type?.label) return type.label;
  const [only, ...others] = type?.components ?? [];
  return only && others.length === 0 ? kindLabel(profile, only) : shortKind(kind);
}

/** True when `kind` is `base` or is composed from it. */
export function isA(profile: Profile, kind: string, base: string): boolean {
  if (kind === base) return true;
  return (profile.types[kind]?.components ?? []).some((component) => isA(profile, component, base));
}

export function fieldValue(node: ModelNode, key: string): string | undefined {
  return node.fields.find((field) => field.key === key)?.value;
}

export function summary(node: ModelNode): string {
  const text =
    node.title ??
    fieldValue(node, "statement") ??
    node.fields.find((field) => field.value_kind === "prose")?.value ??
    "";
  const flat = text.replace(/\s+/g, " ").trim();
  return flat.length > 180 ? `${flat.slice(0, 179)}…` : flat;
}

/** Containment path from the document root down to the node's parent. */
export function ancestors(bundle: Bundle, node: ModelNode): ModelNode[] {
  const path: ModelNode[] = [];
  const seen = new Set([node.id]);
  let parent = node.parent;
  while (parent && !seen.has(parent)) {
    seen.add(parent);
    const current = bundle.byId.get(parent);
    if (!current) break;
    path.unshift(current);
    parent = current.parent;
  }
  return path;
}

/** Kinds that have at least one node, sorted by canonical name. */
export function presentKinds(bundle: Bundle): string[] {
  return [...new Set(bundle.nodes.map((node) => node.kind))].sort();
}

/** A type as Markdown: its fields and what they accept. */
export function typeText(profile: Profile, kind: string): string {
  const fields = Object.entries(profile.types[kind]?.fields ?? {}).map(([name, field]) => {
    const accepts = [...field.values, ...field.targets.map(shortKind)].join(", ");
    const traits = [field.type, field.required ? "required" : "", field.many ? "many" : ""].filter(Boolean).join(", ");
    return `- **${name}** (${traits})${accepts ? `: ${accepts}` : ""}`;
  });
  return [`# ${kindLabel(profile, kind)}`, `\`${kind}\``, fields.join("\n")].filter(Boolean).join("\n\n") + "\n";
}

/** A node as Markdown, to paste it elsewhere. */
export function nodeText(node: ModelNode): string {
  const byKey = Map.groupBy(node.fields, (field) => field.key);
  const lines = [...byKey].filter(([key]) => key !== "title").map(([key, fields]) => {
    const values = fields.map((field) => (field.role ? `${field.value} (${field.role})` : field.value));
    const long = values.some((value) => value.includes("\n"));
    return `**${key.replaceAll("_", " ")}**${long ? "\n\n" : ": "}${values.join(long ? "\n\n" : ", ")}`;
  });
  return [`# ${node.id}${node.title ? ` ${node.title}` : ""}`, ...lines].join("\n\n") + "\n";
}
