import { describe, expect, it } from "vitest";
import { pathId } from "../../../src/lib/model/ids";
import { pathTo, trace } from "../../../src/lib/model/trace";
import { graph, LENDING, LOAN_FILE, world } from "../support/library";

const all = { accepts: () => true };

describe("trace", () => {
  it("traces the shortest path and honors direction and depth", () => {
    const steps = trace(graph, "OBL-07", { ...all, depth: 4, direction: "both" });
    expect(pathTo(steps, "FR-07").map((step) => step.id)).toEqual(["OBL-07", "ADR-CARD-2", "FR-07"]);
    expect(pathTo(steps, "NOPE")).toEqual([]);
    expect(trace(graph, "OBL-07", { ...all, depth: 4, direction: "out" }).size).toBe(1);
    expect(trace(graph, "OBL-07", { ...all, depth: 1, direction: "in" }).has("FR-07")).toBe(false);
    const only = trace(graph, "OBL-07", { depth: 4, direction: "both", accepts: () => false });
    expect([...only.keys()]).toEqual(["OBL-07"]);
  });

  it("climbs structure from a node without falling into its siblings", () => {
    const options = { depth: 4, direction: "both" as const };
    const accepts = (id: string) => id === "EV-LOAN-1" || /^[tf]:/.test(id);
    expect([...trace(world.graph, "EV-LOAN-1", { ...options, accepts }).keys()]).toEqual([
      "EV-LOAN-1",
      "t:_std::docs::event_contract",
      pathId("events/EV-LOAN-1.dall"),
      pathId("events"),
    ]);
    // A type or a folder does lead to what it holds when it is the start.
    const inside = trace(world.graph, pathId("processes"), { depth: 3, direction: "both", accepts: () => true });
    expect([...inside.keys()]).toEqual(expect.arrayContaining([LENDING, LOAN_FILE, "BOOK-LOAN", "BOOK-RETURN"]));
  });
});
