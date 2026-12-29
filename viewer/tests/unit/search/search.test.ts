import { describe, expect, it } from "vitest";
import { createSearch } from "../../../src/lib/search/search";
import { readFileSync } from "node:fs";
import { MATCHES, type Match } from "../../../src/lib/search/search";
import { library } from "../support/fixtures";

type Case = { query: string } & Record<Match, string[]>;

describe("search", () => {
  it("puts literal ID matches first and tolerates typos in text", () => {
    const search = createSearch(library());
    expect(search("@fr-07")[0]?.node.id).toBe("FR-07");
    expect(search("libary card").map(({ node }) => node.id)).toContain("FR-07");
    expect(search("zzzzzz")).toEqual([]);
  });

  it("answers as `dall search`, the best level first", () => {
    const search = createSearch(library());
    const file = new URL("../../../../tests/fixtures/search/library.json", import.meta.url);
    const cases = JSON.parse(readFileSync(file, "utf8")) as Case[];
    for (const { query, ...expected } of cases) {
      const found = search(query);
      const levels = MATCHES.flatMap((level) => expected[level].map((id) => `${level} ${id}`));
      expect(
        found.map(({ node, match }) => `${match} ${node.id}`),
        query,
      ).toEqual(levels);
    }
  });

  it("finds a word between backticks", () => {
    const bundle = library();
    const [first, ...others] = bundle.nodes;
    if (!first) throw new Error("no nodes");
    const field = {
      field: "statement",
      value: { kind: "prose" as const, value: "Run `frob` first." },
      span: { start: 0, end: 0 },
    };
    const search = createSearch({ ...bundle, nodes: [{ ...first, fields: [field] }, ...others] });
    expect(search("frob").map(({ match }) => match)).toEqual(["exact"]);
  });

  it("counts the letters outside the basic plane as `dall search`", () => {
    const bundle = library();
    const [first, ...others] = bundle.nodes;
    if (!first) throw new Error("no nodes");
    const field = { field: "title", value: { kind: "string" as const, value: "𐐀𐐁𐐂𐐃" }, span: { start: 0, end: 0 } };
    const search = createSearch({ ...bundle, nodes: [{ ...first, fields: [field] }, ...others] });
    expect(search("𐐀𐐁𐐂𐐄").map(({ match }) => match)).toEqual(["fuzzy"]);
    expect(search("𐐀𐐆𐐅𐐄")).toEqual([]);
  });
});
