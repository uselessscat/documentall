import { describe, expect, it } from "vitest";
import { ExportError, parseExport } from "../../../src/lib/model/bundle";
import { golden, library } from "../support/fixtures";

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
    expect(() => parseExport(text.replace('"export_version":2', '"export_version":3'))).toThrow(
      /version 3 is not supported/,
    );
    expect(() => parseExport('{"record":"node"}')).toThrow(ExportError);
    expect(() => parseExport("")).toThrow(/empty/);
    expect(() => parseExport(`${text}{oops`)).toThrow(/not valid JSON/);
  });

  it("ignores records and fields added within the same version", () => {
    const bundle = parseExport(`${golden("library")}{"record":"future","x":1}\n`);
    expect(bundle.nodes).toHaveLength(18);
  });
});
