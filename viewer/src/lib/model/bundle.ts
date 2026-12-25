import type { Diagnostic, Gap, Manifest, ModelNode, Profile, Relation } from "./types";

export const SUPPORTED_EXPORT_VERSION = 2;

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
