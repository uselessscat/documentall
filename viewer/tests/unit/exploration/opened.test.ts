import { describe, expect, it } from "vitest";
import { Opened, Tracing, Visited } from "../../../src/lib/exploration/opened.svelte";
import { typeId } from "../../../src/lib/model/ids";
import { world } from "../support/library";

describe("what is open in a trace", () => {
  it("forgets what was open only when it starts somewhere else", () => {
    const tracing = new Tracing(new Visited());
    tracing.begin(world, "OBL-07");
    tracing.visit(world, "ADR-CARD-2");
    tracing.begin(world, "OBL-07");
    expect(tracing.state.history).toEqual(["ADR-CARD-2"]);
    tracing.begin(world, typeId("library::fr"));
    expect(tracing.state.history).toEqual([]);
    expect([...tracing.state.layers]).toEqual(["nodes", "types"]);
  });

  it("is still the same trace when its start is renamed", () => {
    const tracing = new Tracing(new Visited());
    tracing.begin(world, "OLD");
    tracing.visit(world, "FR-07");
    tracing.adopt(world, new Map([["OLD", "OBL-07"]]));
    tracing.begin(world, "OBL-07");
    expect(tracing.state.history).toEqual(["FR-07"]);
  });
});

describe("what was visited", () => {
  it("is one history for every workspace, which another trace does not empty", () => {
    const visited = new Visited();
    const [explorer, tracing] = [new Opened(visited), new Tracing(visited)];
    explorer.visit(world, "FR-07");
    // The default start was not asked for.
    tracing.begin(world, "BOOK-LOAN");
    tracing.visit(world, "ADR-CARD-2");
    tracing.begin(world, "OBL-07", true);
    explorer.visit(world, "FR-07");
    expect(visited.ids).toEqual(["FR-07", "OBL-07", "ADR-CARD-2"]);
    // Closing hides it in its workspace, but the history keeps it.
    tracing.close("ADR-CARD-2");
    expect(visited.ids).toEqual(["FR-07", "OBL-07", "ADR-CARD-2"]);
    // Starting over takes out what was open in that workspace.
    explorer.restart();
    expect(visited.ids).toEqual(["OBL-07", "ADR-CARD-2"]);
  });

  it("follows other names and forgets what is gone", () => {
    const visited = new Visited();
    for (const id of ["GONE", "OLD", "FR-07"]) visited.add(id);
    visited.adopt(world, new Map([["OLD", "OBL-07"]]));
    expect(visited.ids).toEqual(["FR-07", "OBL-07"]);
  });
});
