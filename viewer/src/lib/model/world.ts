// Everything that can be opened: types, nodes, folders and files, in one graph. The
// views treat them alike; only what a card shows depends on the layer.

import { attention } from "./attention";
import type { Bundle } from "./bundle";
import type { SemanticGraph } from "./graph";
import { FILE, FOLDER, folderOf, kindOf, layerOf, pathId, pathOf, typeId, type Layer } from "./ids";
import { kindLabel } from "./kinds";

export interface Element {
  id: string;
  layer: Layer;
  /** Decides its symbol. */
  kind: string;
  /** How it is called: the ID of a node, the label of a type, the name of a file. */
  name: string;
  /** Second line of its box. */
  detail: string;
  /** Nodes of a type, or nodes and types defined in a file or below a folder. */
  count?: number;
  /** Nodes in it that need attention, or the reasons of the node itself. */
  pending: readonly string[];
}

export interface World {
  /** The semantic graph plus types and folders. */
  graph: SemanticGraph;
  elements: ReadonlyMap<string, Element>;
  /** What each element holds, in order. */
  contents: ReadonlyMap<string, readonly string[]>;
  /** What holds each element: its parent, its type, its file. */
  holders: ReadonlyMap<string, readonly string[]>;
  /** Types, folders and nodes that nothing of their own layer holds. */
  tops: Readonly<Record<Layer, readonly string[]>>;
}

const plural = (count: number, one: string) => `${count} ${one}${count === 1 ? "" : "s"}`;

export function buildWorld(bundle: Bundle, semantic: SemanticGraph): World {
  const graph = semantic.copy() as SemanticGraph;
  const contents = new Map<string, Set<string>>();
  const holders = new Map<string, string[]>();
  const tops: Record<Layer, Set<string>> = { types: new Set(), nodes: new Set(), folders: new Set() };
  const counts = new Map<string, number>();
  const links = new Map<string, number>();
  const pending = new Map<string, string[]>();
  const reasons = attention(bundle).byNode;

  /** `holder` holds `id`; both must be in the graph. */
  function hold(holder: string, id: string, field: "contains" | "instance" | "defines") {
    const own = contents.get(holder) ?? new Set();
    if (own.has(id)) return;
    contents.set(holder, own.add(id));
    holders.set(id, [...(holders.get(id) ?? []), holder]);
    graph.mergeEdgeWithKey(JSON.stringify([holder, field, id]), holder, id, {
      type: "contains",
      field,
      role: null,
      inverse: field === "contains" ? "part_of" : field === "instance" ? "type" : "defined_in",
    });
  }
  function folder(path: string): string {
    const id = pathId(path);
    if (graph.hasNode(id)) return id;
    graph.addNode(id, { kind: FOLDER });
    const above = folderOf(path);
    if (above) hold(folder(above), id, "contains");
    else tops.folders.add(id);
    return id;
  }

  const types = Object.entries(bundle.profile.types);
  const declared = types.flatMap(([kind, { file }]) => (file ? [{ kind, file }] : []));
  for (const kind of [...bundle.nodes.map(({ type }) => type), ...types.map(([kind]) => kind)]) {
    graph.mergeNode(typeId(kind), { kind });
  }
  for (const [kind, { components, children }] of types) {
    const source = typeId(kind);
    for (const component of components) {
      const target = typeId(component);
      if (!graph.hasNode(target)) continue;
      graph.mergeEdgeWithKey(JSON.stringify([source, "composes", target]), source, target, {
        type: "schema",
        field: "composes",
        role: null,
        inverse: "composed_by",
      });
    }
    for (const child of children) {
      // A wildcard allows any type; it names no specific target.
      const target = typeId(child);
      if (!graph.hasNode(target)) continue;
      graph.mergeEdgeWithKey(JSON.stringify([source, "child", target]), source, target, {
        type: "schema",
        field: "child",
        role: null,
        inverse: "allowed_in",
      });
    }
  }
  for (const node of bundle.nodes) {
    const parent = node.parent ? bundle.byId.get(node.parent) : undefined;
    if (!parent) {
      tops.types.add(typeId(node.type));
      tops.nodes.add(node.id);
    } else if (parent.type !== node.type) {
      hold(typeId(parent.type), typeId(node.type), "contains");
    }
    for (const child of node.children) if (bundle.byId.has(child)) hold(node.id, child, "contains");
  }
  for (const { kind } of declared) {
    const held = (holders.get(typeId(kind)) ?? []).length > 0;
    if (!held) tops.types.add(typeId(kind));
  }
  // Every folder first: they are listed before the files next to them.
  const files = [
    ...new Set([
      ...bundle.nodes.map(({ file }) => file),
      ...declared.map(({ file }) => file),
      ...(bundle.profile.files ?? []),
    ]),
  ].sort();
  for (const file of files) if (folderOf(file)) folder(folderOf(file));
  for (const file of files) {
    graph.mergeNode(pathId(file), { kind: FILE });
    if (folderOf(file)) hold(folder(folderOf(file)), pathId(file), "contains");
    else tops.folders.add(pathId(file));
  }
  for (const { kind, file } of declared) {
    hold(pathId(file), typeId(kind), "defines");
    for (let at = file; at; at = folderOf(at)) counts.set(pathId(at), (counts.get(pathId(at)) ?? 0) + 1);
  }
  for (const node of bundle.nodes) {
    hold(typeId(node.type), node.id, "instance");
    const inside = [typeId(node.type)];
    for (let at = node.file; at; at = folderOf(at)) inside.push(pathId(at));
    const degree = (bundle.outgoing.get(node.id)?.length ?? 0) + (bundle.incoming.get(node.id)?.length ?? 0);
    for (const id of inside) {
      counts.set(id, (counts.get(id) ?? 0) + 1);
      links.set(id, (links.get(id) ?? 0) + degree);
      if (reasons.has(node.id)) pending.set(id, [...(pending.get(id) ?? []), node.id]);
    }
  }
  // The export follows the logical tree; list roots in the order they are stored in each file.
  const fileRoots = bundle.nodes
    .filter((node) => tops.nodes.has(node.id) || node.external)
    .sort((left, right) => left.span.start - right.span.start);
  for (const node of fileRoots) hold(pathId(node.file), node.id, "defines");

  // Types are linked as their nodes are, once per pair and kind of link.
  semantic.forEachEdge((_key, attributes, _source, _target, source, target) => {
    if (attributes.type === "contains" || source.kind === target.kind) return;
    const key = `${attributes.role ?? attributes.field} ${source.kind} ${target.kind}`;
    graph.mergeEdgeWithKey(key, typeId(source.kind), typeId(target.kind), attributes);
  });

  const elements = new Map<string, Element>();
  graph.forEachNode((id, { kind }) => {
    const layer = layerOf(id);
    const node = bundle.byId.get(id);
    if (node) {
      elements.set(id, {
        id,
        layer,
        kind,
        name: id,
        detail: kindLabel(bundle.profile, kind),
        pending: reasons.get(id) ?? [],
      });
      return;
    }
    const own = [...(contents.get(id) ?? [])].map((other) => graph.getNodeAttribute(other, "kind"));
    const inner = [...(contents.get(id) ?? [])].filter((other) => layerOf(other) === "types").length;
    const [folders, texts] = [FOLDER, FILE].map((one) => own.filter((other) => other === one).length);
    const total = links.get(id) ?? 0;
    const defined = [...(contents.get(id) ?? [])].map((other) =>
      layerOf(other) === "types" ? kindLabel(bundle.profile, kindOf(other)) : other,
    );
    const detail =
      kind === FILE
        ? defined.join(", ")
        : [
            ...(folders ? [plural(folders, "folder")] : []),
            ...(texts ? [plural(texts, "file")] : []),
            ...(inner > 0 ? [plural(inner, "subtype")] : []),
            ...(total > 0 || layer === "types" ? [plural(total, "link")] : []),
          ].join(" · ");
    const name = layer === "types" ? kindLabel(bundle.profile, kind) : (pathOf(id).split("/").at(-1) ?? "");
    elements.set(id, { id, layer, kind, name, detail, count: counts.get(id) ?? 0, pending: pending.get(id) ?? [] });
  });
  return {
    graph,
    elements,
    contents: new Map([...contents].map(([id, own]) => [id, [...own]])),
    holders,
    tops: { types: [...tops.types], nodes: [...tops.nodes], folders: [...tops.folders] },
  };
}

/** Whether `holder` holds `id`, at any depth. */
export function holds(world: World, holder: string, id: string): boolean {
  const above = new Set(world.holders.get(id));
  for (const other of above) for (const next of world.holders.get(other) ?? []) above.add(next);
  return above.has(holder);
}

/** Types and files by their name, folders by their whole path. */
export function findStructures(world: World, text: string): Element[] {
  const needle = text.trim().toLowerCase();
  if (!needle) return [];
  return [...world.elements.values()].filter(({ id, layer, kind, name }) => {
    if (layer === "nodes") return false;
    const full = layer === "types" ? kindOf(id) : kind === FOLDER ? pathOf(id) : name;
    return name.toLowerCase().includes(needle) || full.toLowerCase().includes(needle);
  });
}
