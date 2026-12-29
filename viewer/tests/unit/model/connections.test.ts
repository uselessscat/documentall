import { describe, expect, it } from "vitest";
import { connections } from "../../../src/lib/model/connections";
import { buildGraph } from "../../../src/lib/model/graph";
import { withMention } from "../support/fixtures";
import { bundle, graph } from "../support/library";

describe("connections", () => {
  it("summarizes relations by type", () => {
    const contained = connections(bundle, graph).find(
      (item) => item.from === "library::fr" && item.to === "_std::docs::ac",
    );
    expect(contained).toMatchObject({ names: ["contains"], fromTotal: 1, fromMissing: [], toMissing: [] });
    const satisfied = connections(bundle, graph).find(
      (item) => item.from === "_std::docs::adr" && item.to === "_std::docs::obligation",
    );
    expect(satisfied?.fromMissing).toEqual(["ADR-CARD-1"]);
  });

  it("counts prose mentions as a mention relation between types", () => {
    const mentioned = withMention("FR-07", "statement", "OBL-07");
    const link = connections(mentioned, buildGraph(mentioned)).find(
      (item) => item.from === "library::fr" && item.to === "_std::docs::obligation",
    );
    expect(link).toMatchObject({ names: ["mention"] });
    expect(link?.links.get("FR-07")).toContain("OBL-07");
  });
});
