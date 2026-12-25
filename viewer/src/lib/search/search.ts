import MiniSearch, { type SearchResult } from "minisearch";
import type { Bundle } from "../model/bundle";
import { kindLabel } from "../model/kinds";
import type { ModelNode } from "../model/types";

/**
 * How well a node answers a search, best first: it has every word, or the
 * start of it; it has them with typos; it has only some of them.
 */
export const MATCHES = ["exact", "fuzzy", "related"] as const;
export type Match = (typeof MATCHES)[number];

export interface Found {
  node: ModelNode;
  match: Match;
}

/** Everything that answers a query, the best first. */
export type Search = (query: string) => Found[];

/** `dall search` (src/operations/search.rs) reads the same words. */
const words = (text: string): string[] => text.toLowerCase().match(/[\p{Alphabetic}\p{N}]+/gu) ?? [];

/** The start of a word is enough, except for short ones already finished. */
const isPrefix = (word: string, index: number, all: string[]) => word.length > 2 || index === all.length - 1;

function matchOf(asked: string[], result: SearchResult): Match {
  if (!asked.every((word) => result.queryTerms.includes(word))) return "related";
  const exact = asked.every((word, index) =>
    result.terms.some((term) => term === word || (isPrefix(word, index, asked) && term.startsWith(word))),
  );
  return exact ? "exact" : "fuzzy";
}

/**
 * Full-text index over ID, type, title and every other value. The rules are
 * those of `dall search`, and tests/fixtures/search holds both to them.
 */
export function createSearch(bundle: Bundle): Search {
  const index = new MiniSearch<{ id: string; kind: string; title: string; text: string }>({
    fields: ["id", "kind", "title", "text"],
    tokenize: words,
    searchOptions: {
      prefix: isPrefix,
      fuzzy: (word) => (word.length > 4 ? 0.2 : false),
      combineWith: "OR",
      boost: { id: 6, title: 3 },
    },
  });
  const textOf = (node: ModelNode, wanted: (key: string) => boolean) =>
    node.fields
      .filter((field) => field.value_kind !== "ref" && wanted(field.key))
      .map((field) => field.value)
      .join("\n");
  index.addAll(
    bundle.nodes.map((node) => ({
      id: node.id,
      kind: `${node.kind} ${kindLabel(bundle.profile, node.kind)}`,
      title: textOf(node, (key) => key === "title"),
      text: textOf(node, (key) => key !== "title"),
    })),
  );

  return (query) => {
    const text = query.trim();
    if (!text) return bundle.nodes.map((node) => ({ node, match: "exact" }));
    // IDs are the primary handle: literal ID matches always come first, since
    // the words of an ID are also found apart.
    const needle = text.replace(/^@/, "").toLowerCase();
    const literal = bundle.nodes
      .filter((node) => node.id.toLowerCase().includes(needle))
      .sort((a, b) => a.id.length - b.id.length || (a.id < b.id ? -1 : 1));
    const seen = new Set(literal);
    const asked = [...new Set(words(text))];
    const scored = asked.length === 0 ? [] : index.search(asked.join(" "));
    const others = scored
      .flatMap((result) => {
        const node = bundle.byId.get(result.id as string);
        if (!node || seen.has(node)) return [];
        // Rounded, so that the order of the sums does not decide a tie.
        return [{ node, match: matchOf(asked, result), score: Math.round(result.score * 1e6) }];
      })
      .sort(
        (a, b) =>
          MATCHES.indexOf(a.match) - MATCHES.indexOf(b.match) || b.score - a.score || (a.node.id < b.node.id ? -1 : 1),
      );
    return [
      ...literal.map((node) => ({ node, match: "exact" as const })),
      ...others.map(({ node, match }) => ({ node, match })),
    ];
  };
}
