import { attention } from "../model/attention";
import type { Bundle } from "../model/bundle";
import { cardRank, FILE, kindOf, layerOf, pathId, typeId, type Layer } from "../model/ids";
import { basesOf, kindLabel, presentKinds, uniqueKind } from "../model/kinds";
import type { ModelNode } from "../model/types";
import { findStructures, type World } from "../model/world";
import type { Search } from "./search";

export interface FacetOption {
  value: string;
  label: string;
  /** Its name in the profile, when the label is another. */
  hint: string;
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

function facetValues(bundle: Bundle, node: ModelNode, key: string): string[] {
  switch (key) {
    case "kind":
      // Also those it is composed from, as `dall search --type`.
      return basesOf(bundle.profile, node.type);
    case "field":
      // By its name, whatever the type that declares it.
      return node.fields.map(({ field }) => field);
    case "attention":
      return attention(bundle).byNode.get(node.id) ?? [];
    default:
      return [];
  }
}

/**
 * Facets of the language, the same for every model. Of what a profile declares,
 * they ask which fields a document has; what they say is searched as text.
 */
const FACETS = [
  { key: "kind", label: "Type" },
  { key: "field", label: "Field" },
  { key: "attention", label: "Needs attention" },
];

export function facets(bundle: Bundle): Facet[] {
  const kinds = presentKinds(bundle);
  const present = new Set(kinds);
  return FACETS.flatMap(({ key, label }) => {
    const counts = new Map<string, number>();
    for (const node of bundle.nodes) {
      for (const value of new Set(facetValues(bundle, node, key))) {
        if (key !== "kind" || present.has(value)) counts.set(value, (counts.get(value) ?? 0) + 1);
      }
    }
    if (counts.size === 0) return [];
    const options = [...counts].map(([value, count]) => ({ value, count, ...optionName(bundle, kinds, key, value) }));
    options.sort((a, b) => a.label.localeCompare(b.label) || a.hint.localeCompare(b.hint));
    return [{ key, label, options }];
  });
}

function optionName(
  bundle: Bundle,
  kinds: readonly string[],
  key: string,
  value: string,
): { label: string; hint: string } {
  if (key === "kind") return { label: kindLabel(bundle.profile, value), hint: uniqueKind(kinds, value) };
  return { label: value.replaceAll("_", " "), hint: "" };
}

/** Options with every word of `query`, those in `first` before the rest. */
export function findOptions(facet: Facet, query: string, first: readonly string[] = []): FacetOption[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const rank = ({ value }: FacetOption) => (first.includes(value) ? 0 : 1);
  return facet.options
    .filter(({ label, value }) => {
      const text = `${label} ${value}`.toLowerCase();
      return words.every((word) => text.includes(word));
    })
    .sort((a, b) => rank(a) - rank(b));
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
      active.every(([key, values]) => facetValues(bundle, node, key).some((value) => values.includes(value))),
    );
}

export const isFiltering = ({ q, values }: Filters): boolean =>
  q.trim() !== "" || Object.values(values).some((accepted) => accepted.length > 0);

/**
 * IDs selected for a filter, in the visible layers. Types, folders and files
 * pass when the filters name them, and without the Nodes layer the type and
 * file of each match stand for it. With `context`, each match also brings its
 * type, its file and its neighbors one hop away, so its parents, children,
 * references and mentions stay visible.
 */
function filteredIds(
  world: World,
  filters: Filters,
  matches: readonly ModelNode[],
  layers: ReadonlySet<Layer>,
  context: boolean,
): string[] {
  const { q, values } = filters;
  const { kind = [], field = [], attention: reasons = [] } = values;
  const named = new Set(q.trim() ? findStructures(world, q).map(({ id }) => id) : world.elements.keys());
  const standing = new Set<string>();
  const around = new Set<string>();
  for (const node of matches) {
    if (context || !layers.has("nodes")) {
      standing.add(typeId(node.type));
      standing.add(pathId(node.file));
    }
    if (context && world.graph.hasNode(node.id)) {
      world.graph.forEachNeighbor(node.id, (other) => {
        if (other !== node.id) around.add(other);
      });
    }
  }
  const structures = [...world.elements.keys()].filter((id) => {
    const layer = layerOf(id);
    if (layer === "nodes" || !layers.has(layer)) return false;
    if (standing.has(id) || around.has(id)) return true;
    // Only nodes have fields and reasons.
    if (field.length > 0 || reasons.length > 0 || !named.has(id)) return false;
    return kind.length === 0 || (layer === "types" && kind.includes(kindOf(id)));
  });
  const matched = new Set(matches.map(({ id }) => id));
  const neighbors = layers.has("nodes")
    ? [...around].filter((id) => layerOf(id) === "nodes" && !matched.has(id)).sort()
    : [];
  // Files often have the name of their node, which comes first.
  const isFile = (id: string) => world.elements.get(id)?.kind === FILE;
  return [
    ...structures.filter((id) => !isFile(id)).sort((a, b) => cardRank(a) - cardRank(b)),
    ...(layers.has("nodes") ? matches.map((node) => node.id) : []),
    ...neighbors,
    ...structures.filter(isFile),
  ];
}

/** IDs that pass the filters themselves, for Traceability and other filtered views. */
export function matchingIds(
  world: World,
  filters: Filters,
  matches: readonly ModelNode[],
  layers: ReadonlySet<Layer>,
): string[] {
  return filteredIds(world, filters, matches, layers, false);
}

/** IDs that Explore shows with a filter: whatever matches, with its one-hop context. */
export function shownIds(
  world: World,
  filters: Filters,
  matches: readonly ModelNode[],
  layers: ReadonlySet<Layer>,
): string[] {
  return filteredIds(world, filters, matches, layers, true);
}
