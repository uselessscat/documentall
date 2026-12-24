import { kindLabel, presentKinds, shortKind, type Bundle } from "./bundle";
import type { Search } from "./search";
import type { ModelNode } from "./types";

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

/** Non-enum fields that classify nodes rather than describe them. */
const CLASSIFIERS = new Set(["owner", "scope", "release", "area"]);
const MAX_OPTIONS = 40;

function facetValues(bundle: Bundle, node: ModelNode, key: string): string[] {
  switch (key) {
    case "kind":
      return [node.kind];
    case "ack":
      return [node.ack_status];
    case "folder":
      return [node.file.includes("/") ? (node.file.split("/")[0] ?? "") : "(root)"];
    case "role":
      return (bundle.outgoing.get(node.id) ?? []).flatMap((relation) => relation.role ?? []);
    default:
      return key.startsWith("f.")
        ? node.fields.filter((field) => field.key === key.slice(2)).map((field) => field.value)
        : [];
  }
}

/** Facets worth offering, derived from the profile and the values in use. */
export function facets(bundle: Bundle): Facet[] {
  const fieldKeys = new Set<string>();
  for (const kind of presentKinds(bundle)) {
    for (const [name, def] of Object.entries(bundle.profile.types[kind]?.fields ?? {})) {
      const classifies = def.type === "enum" || (CLASSIFIERS.has(name) && def.type !== "ref");
      if (classifies) fieldKeys.add(name);
    }
  }
  const candidates = [
    { key: "kind", label: "Type" },
    ...[...fieldKeys].sort().map((name) => ({ key: `f.${name}`, label: name.replaceAll("_", " ") })),
    { key: "role", label: "Role" },
    { key: "folder", label: "Folder" },
    { key: "ack", label: "Acknowledgement" },
  ];
  return candidates.flatMap(({ key, label }) => {
    const counts = new Map<string, number>();
    for (const node of bundle.nodes) {
      for (const value of new Set(facetValues(bundle, node, key))) {
        counts.set(value, (counts.get(value) ?? 0) + 1);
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

const RESERVED_PARAMS = new Set(["q", "sort", "dir", "edge", "min", "all"]);

export function filtersFromParams(params: URLSearchParams): Filters {
  const values: Record<string, string[]> = {};
  for (const key of new Set(params.keys())) {
    if (!RESERVED_PARAMS.has(key)) values[key] = params.getAll(key);
  }
  return { q: params.get("q") ?? "", values };
}

/** Values of one facet are alternatives; different facets must all match. */
export function applyFilters(bundle: Bundle, search: Search, filters: Filters): ModelNode[] {
  const active = Object.entries(filters.values).filter(([, values]) => values.length > 0);
  return search(filters.q).filter((node) =>
    active.every(([key, values]) =>
      facetValues(bundle, node, key).some((value) => values.includes(value)),
    ),
  );
}
