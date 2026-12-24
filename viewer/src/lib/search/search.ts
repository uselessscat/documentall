import MiniSearch from "minisearch";
import type { Bundle } from "../model/bundle";
import { kindLabel } from "../model/kinds";
import type { ModelNode } from "../model/types";

export type Search = (query: string) => ModelNode[];

/** Full-text index over ID, title, kind and every text value. */
export function createSearch(bundle: Bundle): Search {
  const index = new MiniSearch<{ id: string; title: string; kind: string; text: string }>({
    fields: ["id", "title", "kind", "text"],
    searchOptions: {
      prefix: true,
      fuzzy: (term) => (term.length > 4 ? 0.2 : false),
      combineWith: "AND",
      boost: { id: 6, title: 3 },
    },
  });
  index.addAll(
    bundle.nodes.map((node) => ({
      id: node.id,
      title: node.title ?? "",
      kind: `${node.kind} ${kindLabel(bundle.profile, node.kind)}`,
      text: node.fields
        .filter((field) => field.value_kind !== "ref" && field.key !== "title")
        .map((field) => field.value)
        .join("\n"),
    })),
  );

  return (query) => {
    const text = query.trim();
    if (!text) return bundle.nodes;
    // IDs are the primary handle: literal ID matches always come first, since
    // the tokenizer splits IDs on punctuation.
    const needle = text.replace(/^@/, "").toLowerCase();
    const byId = bundle.nodes
      .filter((node) => node.id.toLowerCase().includes(needle))
      .sort((a, b) => a.id.length - b.id.length || (a.id < b.id ? -1 : 1));
    const found = new Set(byId);
    for (const result of index.search(text)) {
      const node = bundle.byId.get(result.id as string);
      if (node) found.add(node);
    }
    return [...found];
  };
}
