import { attention } from "../model/attention";
import type { Bundle } from "../model/bundle";
import { cardRank, FILE, kindOf, layerOf, pathId, pathOf, typeId, type Layer } from "../model/ids";
import { basesOf, kindLabel, presentKinds, shortKind } from "../model/kinds";
import type { ModelNode } from "../model/types";
import { findStructures, type World } from "../model/world";
import type { Search } from "./search";

export interface FacetOption {
  value: string;
  label: string;
  count: number;
}

export interface Facet {
  key: string;
  label: string;
  options: FacetOption[];
}

/** Active filters as they appear in the URL: facet key -> accepted values. */
export interface Filters {
  q: string;
  values: Record<string, string[]>;
}

const MAX_OPTIONS = 40;

function facetValues(bundle: Bundle, node: ModelNode, key: string): string[] {
  switch (key) {
    case "kind":
      // Also those it is composed from, as `dall search --kind`.
      return basesOf(bundle.profile, node.kind);
    case "attention":
      return attention(bundle).byNode.get(node.id) ?? [];
    case "folder":
      return [node.file.includes("/") ? (node.file.split("/")[0] ?? "") : "(root)"];
    default:
      return [];
  }
}

/**
 * Facets of the language and of navigation, the same for every model. What a
 * profile declares for its types is searched as text and seen in the cards.
 */
const FACETS = [
  { key: "kind", label: "Type" },
  { key: "attention", label: "Needs attention" },
  { key: "folder", label: "Folder" },
];

export function facets(bundle: Bundle): Facet[] {
  const present = new Set(presentKinds(bundle));
  return FACETS.flatMap(({ key, label }) => {
    const counts = new Map<string, number>();
    for (const node of bundle.nodes) {
      for (const value of new Set(facetValues(bundle, node, key))) {
        if (key !== "kind" || present.has(value)) counts.set(value, (counts.get(value) ?? 0) + 1);
      }
    }
    if (counts.size === 0 || counts.size > MAX_OPTIONS) return [];
    const labels = new Map([...counts.keys()].map((value) => [value, optionLabel(bundle, key, value)]));
    const options = [...counts]
      .map(([value, count]) => ({ value, count, label: labels.get(value) ?? value }))
      .sort((a, b) => a.label.localeCompare(b.label));
    return [{ key, label, options }];
  });
}

function optionLabel(bundle: Bundle, key: string, value: string): string {
  if (key !== "kind") return value;
  const label = kindLabel(bundle.profile, value);
  const repeated = presentKinds(bundle).some(
    (kind) => kind !== value && kindLabel(bundle.profile, kind) === label,
  );
  return repeated ? `${label} (${shortKind(value)})` : label;
}

export function filtersFromParams(params: URLSearchParams): Filters {
  const values: Record<string, string[]> = {};
  for (const { key } of FACETS) {
    if (params.has(key)) values[key] = params.getAll(key);
  }
  return { q: params.get("q") ?? "", values };
}

/** The parameters of `params` that filter, to take them to another address. */
export function filterParams(params: URLSearchParams): Record<string, string[]> {
  const { q, values } = filtersFromParams(params);
  return q ? { q: [q], ...values } : values;
}

/**
 * Values of one facet are alternatives; different facets must all match. A
 * filter leaves things out, so having only some of the words is not enough.
 */
export function applyFilters(bundle: Bundle, search: Search, filters: Filters): ModelNode[] {
  const active = Object.entries(filters.values).filter(([, values]) => values.length > 0);
  return search(filters.q)
    .filter(({ match }) => match !== "related")
    .map(({ node }) => node)
    .filter((node) =>
      active.every(([key, values]) =>
        facetValues(bundle, node, key).some((value) => values.includes(value)),
      ),
    );
}

export const isFiltering = ({ q, values }: Filters): boolean =>
  q.trim() !== "" || Object.values(values).some((accepted) => accepted.length > 0);

/**
 * Everything that passes the filters, in the visible layers. Types, folders
 * and files pass when the filters name them; without nodes to show, the type
 * and the file of each match stand for it.
 */
export function matchingIds(
  world: World,
  filters: Filters,
  matches: readonly ModelNode[],
  layers: ReadonlySet<Layer>,
): string[] {
  const { q, values } = filters;
  const { kind = [], folder = [], attention: reasons = [] } = values;
  const named = new Set(q.trim() ? findStructures(world, q).map(({ id }) => id) : world.elements.keys());
  const standing = new Set<string>();
  if (!layers.has("nodes")) {
    for (const node of matches) {
      standing.add(typeId(node.kind));
      standing.add(pathId(node.file));
    }
  }
  const structures = [...world.elements.keys()].filter((id) => {
    const layer = layerOf(id);
    if (layer === "nodes" || !layers.has(layer)) return false;
    if (standing.has(id)) return true;
    if (reasons.length > 0 || !named.has(id)) return false;
    if (layer === "types") return folder.length === 0 && (kind.length === 0 || kind.includes(kindOf(id)));
    return kind.length === 0 && (folder.length === 0 || folder.includes(pathOf(id)));
  });
  // Files often have the name of their node, which comes first.
  const isFile = (id: string) => world.elements.get(id)?.kind === FILE;
  return [
    ...structures.filter((id) => !isFile(id)).sort((a, b) => cardRank(a) - cardRank(b)),
    ...(layers.has("nodes") ? matches.map((node) => node.id) : []),
    ...structures.filter(isFile),
  ];
}
