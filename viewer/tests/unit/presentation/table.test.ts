import { describe, expect, it } from "vitest";
import { linkedNodes, tableRows } from "../../../src/lib/presentation/table";
import { withMention } from "../support/fixtures";
import { bundle, node } from "../support/library";

const rows = (...unfolded: string[]) =>
  tableRows(bundle, [node("FR-07"), node("OBL-07")], new Set(unfolded)).map(
    ({ depth, relation, node: { id } }) => `${"  ".repeat(depth)}${relation && `${relation} `}${id}`,
  );

describe("rows of the table", () => {
  it("puts what a node is linked to below it, saying how", () => {
    expect(rows()).toEqual(["FR-07", "OBL-07"]);
    expect(rows("FR-07")).toEqual([
      "FR-07",
      "  derives from → BOOK-LOAN",
      "  constrained by → ADR-CARD-2",
      "  contains AC-LOAN-1",
      "  contains AC-LOAN-2",
      "OBL-07",
    ]);
  });

  it("shows an outgoing mention and keeps incoming mentions when unfolding", () => {
    const mentioned = withMention("FR-07", "statement", "OBL-07");
    const fr = mentioned.byId.get("FR-07");
    const obl = mentioned.byId.get("OBL-07");
    if (!fr || !obl) throw new Error("missing fixture node");
    expect(linkedNodes(mentioned, fr).get("OBL-07")).toEqual(["mention →"]);
    expect(linkedNodes(mentioned, obl).get("FR-07")).toContain("mentioned in");
    const rows = tableRows(mentioned, [fr], new Set(["FR-07"]));
    expect(rows.map(({ relation, node: { id } }) => `${relation} ${id}`)).toContain("mention → OBL-07");
  });

  it("unfolds a link too, without leading back to where it comes from", () => {
    expect(rows("FR-07", "FR-07/ADR-CARD-2")).toContain("    satisfies → OBL-07");
    expect(rows("FR-07", "FR-07/ADR-CARD-2").filter((row) => row.endsWith("FR-07"))).toEqual(["FR-07"]);
    // Below a row that is folded, nothing is seen.
    expect(rows("FR-07/ADR-CARD-2")).toEqual(["FR-07", "OBL-07"]);
    const [criterion] = tableRows(bundle, [node("FR-07")], new Set(["FR-07"])).filter(
      ({ node: { id } }) => id === "AC-LOAN-1",
    );
    expect(criterion?.path).toBe("FR-07/AC-LOAN-1");
    expect(criterion?.foldable).toBe(false);
  });
});
