import { describe, expect, it } from "vitest";
import { attention } from "../../src/lib/attention";
import { ExportError, isA, kindLabel, parseExport } from "../../src/lib/bundle";
import { applyFilters, facets, filtersFromParams } from "../../src/lib/filters";
import { createSearch } from "../../src/lib/search";
import { library, golden } from "./fixtures";

describe("parseExport", () => {
  it.each(["library", "demo"] as const)("reads every record of %s", (name) => {
    const bundle = parseExport(golden(name));
    expect(bundle.nodes).toHaveLength(bundle.manifest.counts.nodes);
    expect(bundle.relations).toHaveLength(bundle.manifest.counts.relations);
    expect(bundle.diagnostics).toHaveLength(bundle.manifest.counts.diagnostics);
  });

  it("indexes incoming and outgoing relations", () => {
    const bundle = library();
    expect(bundle.outgoing.get("FR-07")?.map((r) => r.to)).toContain("BOOK-LOAN");
    expect(bundle.incoming.get("BOOK-LOAN")?.map((r) => r.from)).toContain("FR-07");
  });

  it("rejects other versions, formats and broken lines", () => {
    const text = golden("library");
    expect(() => parseExport(text.replace('"export_version":1', '"export_version":2'))).toThrow(
      /version 2 is not supported/,
    );
    expect(() => parseExport('{"record":"node"}')).toThrow(ExportError);
    expect(() => parseExport("")).toThrow(/empty/);
    expect(() => parseExport(`${text}{oops`)).toThrow(/not valid JSON/);
  });

  it("ignores records and fields added within the same version", () => {
    const bundle = parseExport(`${golden("library")}{"record":"future","x":1}\n`);
    expect(bundle.nodes).toHaveLength(18);
  });

  it("knows composed types", () => {
    const { profile } = library();
    expect(isA(profile, "library::fr", "_std::docs::fr")).toBe(true);
    expect(isA(profile, "library::fr", "_std::docs::adr")).toBe(false);
    expect(kindLabel(profile, "library::fr")).toBe("Functional requirement");
  });
});

describe("search and filters", () => {
  it("puts literal ID matches first and tolerates typos in text", () => {
    const search = createSearch(library());
    expect(search("@fr-07")[0]?.id).toBe("FR-07");
    expect(search("libary card").map((node) => node.id)).toContain("FR-07");
    expect(search("zzzzzz")).toEqual([]);
  });

  it("matches any value of a facet and every facet", () => {
    const bundle = library();
    const search = createSearch(bundle);
    const ids = (query: string) =>
      applyFilters(bundle, search, filtersFromParams(new URLSearchParams(query))).map((node) => node.id);
    expect(ids("kind=library::fr&kind=_std::docs::adr").sort()).toEqual(["ADR-CARD-1", "ADR-CARD-2", "FR-07"]);
    expect(ids("kind=library::fr&folder=decisions")).toEqual([]);
    expect(facets(bundle).map((facet) => facet.key)).toEqual(["kind", "folder"]);
  });

  it("derives what needs attention and filters by it", () => {
    expect(attention(library()).total).toBe(0);
    const text = golden("library").replace('"flag":null', '"flag":"suspicious"');
    const bundle = parseExport(text);
    const flagged = bundle.nodes.filter((node) => node.flag);
    expect(flagged).toHaveLength(1);
    expect([...attention(bundle).byNode]).toEqual([[flagged[0]?.id, ["flagged"]]]);
    const filters = filtersFromParams(new URLSearchParams("attention=flagged"));
    expect(applyFilters(bundle, createSearch(bundle), filters)).toEqual(flagged);
  });
});
