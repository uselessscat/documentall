import { describe, expect, it } from "vitest";
import { attention } from "../../../src/lib/model/attention";
import { parseExport } from "../../../src/lib/model/bundle";
import { applyFilters, filtersFromParams } from "../../../src/lib/search/filters";
import { createSearch } from "../../../src/lib/search/search";
import { golden, library } from "../support/fixtures";

describe("attention", () => {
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

  it("tells once that the evidence of a check fails", () => {
    const node = library().nodes[0]?.id;
    const finding = {
      code: "W-TEST-FAILED",
      severity: "warning",
      node,
      field: "_test",
      file: "a.dall",
      message: "failed",
    };
    const gap = {
      record: "gap",
      check: "done",
      origin: "fr",
      kind: "test",
      source: node,
      source_type: "fr",
      missing: [],
      scope: null,
      ...finding,
    };
    const lines = [
      golden("library").trimEnd(),
      JSON.stringify({ record: "diagnostic", ...finding }),
      JSON.stringify(gap),
    ];
    expect([...attention(parseExport(lines.join("\n"))).byNode]).toEqual([[node, ["unmet check"]]]);
  });
});
