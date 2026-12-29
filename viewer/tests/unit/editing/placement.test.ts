import { describe, expect, it } from "vitest";
import { canHold, creatableKinds, idProblem, moveOp } from "../../../src/lib/editing/placement";
import { nodeOf } from "../support/fixtures";
import { bundle, node } from "../support/library";

describe("placement", () => {
  it("offers the types the profile allows", () => {
    expect(creatableKinds(bundle.profile, node("FR-07"))).toEqual(["_std::docs::ac"]);
    expect(creatableKinds(bundle.profile, node("AC-LOAN-1"))).toEqual([]);
    expect(creatableKinds(bundle.profile, null)).toContain("library::fr");
  });

  it("accepts a type composed from an allowed one", () => {
    const open = structuredClone(bundle);
    const ac = open.profile.types["_std::docs::ac"]!;
    open.profile.types["my::ac"] = { ...ac, components: ["_std::docs::ac"] };
    open.profile.types["my::fr::ac"] = { ...ac, components: ["_std::docs::ac"], owner: "my::fr" };
    expect(creatableKinds(open.profile, nodeOf(open, "FR-07"))).toEqual(["_std::docs::ac", "my::ac"]);
    const own = nodeOf(open, "AC-LOAN-1");
    own.type = "my::ac";
    expect(canHold(open, nodeOf(open, "FR-07"), own)).toBe(true);
  });

  it("tells why an ID cannot be used", () => {
    expect(idProblem(bundle, "")).toMatch(/required/);
    expect(idProblem(bundle, "a b")).toMatch(/letters/);
    expect(idProblem(bundle, "FR-07")).toBe("FR-07 already exists");
    expect(idProblem(bundle, "FR-08")).toBe("");
  });

  it("moves only where the type is accepted", () => {
    expect(canHold(bundle, node("BOOK-RETURN"), node("BOOK-LOAN.ACTIVITY-1"))).toBe(true);
    expect(canHold(bundle, node("FR-07"), node("BOOK-LOAN.ACTIVITY-1"))).toBe(false);
    expect(canHold(bundle, node("FR-07"), node("FR-07"))).toBe(false);
    expect(moveOp("A", "B", "start")).toEqual({ op: "move", id: "A", parent: "B", position: "start" });
    expect(moveOp("A", "B", "after:C")).toEqual({ op: "move", id: "A", parent: "B", after: "C" });
    expect(moveOp("A", "B", "after:C", true)).toEqual({
      op: "move",
      id: "A",
      parent: "B",
      after: "C",
      external: true,
    });
  });

  it("never moves a node inside itself", () => {
    const open = structuredClone(bundle);
    for (const type of Object.values(open.profile.types)) type.children = ["*"];
    nodeOf(open, "AC-LOAN-1").file = "separate.dall";
    expect(canHold(open, nodeOf(open, "AC-LOAN-1"), nodeOf(open, "FR-07"))).toBe(false);
    expect(canHold(open, nodeOf(open, "FR-07"), nodeOf(open, "BOOK-LOAN"))).toBe(true);
  });
});
