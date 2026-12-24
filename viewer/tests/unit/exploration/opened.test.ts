import { describe, expect, it } from "vitest";
import { Tracing } from "../../../src/lib/exploration/opened.svelte";
import { typeId } from "../../../src/lib/model/ids";
import { world } from "../support/library";

describe("what is open in a trace", () => {
  it("forgets what was open only when it starts somewhere else", () => {
    const tracing = new Tracing();
    tracing.begin(world, "OBL-07");
    tracing.visit(world, "ADR-CARD-2");
    tracing.begin(world, "OBL-07");
    expect(tracing.state.history).toEqual(["ADR-CARD-2"]);
    tracing.begin(world, typeId("library::fr"));
    expect(tracing.state.history).toEqual([]);
    expect([...tracing.state.layers]).toEqual(["nodes", "types"]);
  });

  it("is still the same trace when its start is renamed", () => {
    const tracing = new Tracing();
    tracing.begin(world, "OLD");
    tracing.visit(world, "FR-07");
    tracing.adopt(world, new Map([["OLD", "OBL-07"]]));
    tracing.begin(world, "OBL-07");
    expect(tracing.state.history).toEqual(["FR-07"]);
  });
});
