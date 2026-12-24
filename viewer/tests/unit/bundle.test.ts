import { describe, expect, it } from "vitest";
import { attention } from "../../src/lib/attention";
import { ExportError, isA, kindLabel, parseExport } from "../../src/lib/bundle";
import { applyFilters, facets, filtersFromParams } from "../../src/lib/filters";
import { createSearch } from "../../src/lib/search";
import { bank, golden, nodeOf } from "./fixtures";

describe("parseExport", () => {
  it.each(["bank", "demo"] as const)("reads every record of %s", (name) => {
    const bundle = parseExport(golden(name));
    expect(bundle.nodes).toHaveLength(bundle.manifest.counts.nodes);
    expect(bundle.relations).toHaveLength(bundle.manifest.counts.relations);
    expect(bundle.diagnostics).toHaveLength(bundle.manifest.counts.diagnostics);
  });

  it("indexes incoming and outgoing relations", () => {
    const bundle = bank();
    expect(bundle.outgoing.get("FR-14")?.map((r) => r.to)).toContain("BP.AD.PR-3");
    expect(bundle.incoming.get("BP.AD.PR-3")?.map((r) => r.from)).toContain("FR-14");
  });

  it("rejects other versions, formats and broken lines", () => {
    const text = golden("bank");
    expect(() => parseExport(text.replace('"export_version":1', '"export_version":2'))).toThrow(
      /version 2 is not supported/,
    );
    expect(() => parseExport('{"record":"node"}')).toThrow(ExportError);
    expect(() => parseExport("")).toThrow(/empty/);
    expect(() => parseExport(`${text}{oops`)).toThrow(/not valid JSON/);
  });

  it("ignores records and fields added within the same version", () => {
    const bundle = parseExport(`${golden("bank")}{"record":"future","x":1}\n`);
    expect(bundle.nodes).toHaveLength(18);
  });

  it("knows composed types", () => {
    const { profile } = bank();
    expect(isA(profile, "bank::fr", "_std::docs::fr")).toBe(true);
    expect(isA(profile, "bank::fr", "_std::docs::adr")).toBe(false);
    expect(kindLabel(profile, "bank::fr")).toBe("Functional requirement");
  });
});

describe("search and filters", () => {
  it("puts literal ID matches first and tolerates typos in text", () => {
    const search = createSearch(bank());
    expect(search("@fr-14")[0]?.id).toBe("FR-14");
    expect(search("informd consent").map((node) => node.id)).toContain("FR-14");
    expect(search("zzzzzz")).toEqual([]);
  });

  it("matches any value of a facet and every facet", () => {
    const bundle = bank();
    const search = createSearch(bundle);
    const ids = (query: string) =>
      applyFilters(bundle, search, filtersFromParams(new URLSearchParams(query))).map((node) => node.id);
    expect(ids("kind=bank::fr&kind=_std::docs::adr").sort()).toEqual(["ADR.PRIV-1", "ADR.PRIV-2", "FR-14"]);
    expect(ids("kind=bank::fr&folder=decisions")).toEqual([]);
    expect(facets(bundle).map((facet) => facet.key)).toContain("f.status");
  });

  it("has nothing pending in a clean model", () => {
    const bundle = bank();
    expect(attention(bundle).total).toBe(0);
    nodeOf(bundle, "FR-14").flag = "suspicious";
    expect(attention(bundle).flagged.map((node) => node.id)).toEqual(["FR-14"]);
  });
});
