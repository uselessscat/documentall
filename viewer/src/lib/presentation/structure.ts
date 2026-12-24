// How the card of a type, a folder or a file groups what it holds.

import type { Bundle } from "../model/bundle";
import { edgeLabel } from "../model/graph";
import { FILE, FOLDER, layerOf } from "../model/ids";
import type { CoverageRule, Profile } from "../model/types";
import type { Element, World } from "../model/world";

/** What it holds, except the instances of a type: those are its boxes. */
export function contentGroups(world: World, element: Element): [string, string[]][] {
  const own = world.contents.get(element.id) ?? [];
  const kindOfElement = (id: string) => world.elements.get(id)?.kind;
  if (element.layer === "types") return [["Subtypes", own.filter((id) => layerOf(id) === "types")]];
  if (element.kind === FILE) {
    return [
      ["Types defined here", own.filter((id) => layerOf(id) === "types")],
      ["Nodes defined here", own.filter((id) => layerOf(id) === "nodes")],
    ];
  }
  return [
    ["Folders", own.filter((id) => kindOfElement(id) === FOLDER)],
    ["Files", own.filter((id) => kindOfElement(id) === FILE)],
  ];
}

/** Other types a type is linked to, by the name of the link. */
export function typeLinks(world: World, id: string): Map<string, Set<string>> {
  const groups = new Map<string, Set<string>>();
  world.graph.forEachEdge(id, (_key, attributes, source, target) => {
    if (attributes.type === "contains") return;
    const label = source === id ? `${edgeLabel(attributes)} →` : `← ${edgeLabel(attributes)}`;
    groups.set(label, (groups.get(label) ?? new Set()).add(source === id ? target : source));
  });
  return new Map([...groups].sort(([a], [b]) => a.localeCompare(b)));
}

/** Coverage rules that mention a type. */
export function rulesAbout(profile: Profile, kind: string): CoverageRule[] {
  return profile.coverage.filter((rule) =>
    [rule.source_type, rule.target_type, rule.child_type, ...rule.from_types].includes(kind),
  );
}

/** How many nodes of each type are in a file or below a folder, the most common first. */
export function kindCounts(bundle: Bundle, path: string): [string, number][] {
  const counts = new Map<string, number>();
  for (const node of bundle.nodes) {
    if (node.file === path || node.file.startsWith(`${path}/`)) counts.set(node.kind, (counts.get(node.kind) ?? 0) + 1);
  }
  return [...counts].sort((a, b) => b[1] - a[1]);
}
