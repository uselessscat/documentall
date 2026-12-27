import { describe, expect, it } from "vitest";
import { Arrangement } from "../../../src/lib/exploration/arrangement.svelte";
import { world } from "../support/library";

const pinned = (...ids: string[]) => {
  const table = new Arrangement();
  for (const id of ids) table.pin(id);
  return table;
};

describe("arrangement of the table", () => {
  it("pins in order, moves what is pinned and starts over", () => {
    const table = pinned("FR-07", "OBL-07", "BOOK-LOAN");
    table.move("BOOK-LOAN", 0);
    expect(table.pinned).toEqual(["BOOK-LOAN", "FR-07", "OBL-07"]);
    table.move("BOOK-LOAN", 9);
    table.move("FR-07", -1);
    table.move("ADR-CARD-1", 0);
    expect(table.pinned).toEqual(["FR-07", "OBL-07", "BOOK-LOAN"]);
    table.pin("OBL-07");
    expect(table.pinned).toEqual(["FR-07", "BOOK-LOAN"]);
    table.fold("FR-07");
    table.restart();
    expect([table.pinned, [...table.unfolded]]).toEqual([[], []]);
  });

  it("follows other names and forgets what is gone", () => {
    const table = pinned("GONE", "OLD", "FR-07");
    for (const path of ["OLD", "OLD/FR-07", "FR-07/GONE"]) table.fold(path);
    table.adopt(world, new Map([["OLD", "OBL-07"]]));
    expect(table.pinned).toEqual(["OBL-07", "FR-07"]);
    expect([...table.unfolded]).toEqual(["OBL-07", "OBL-07/FR-07"]);
    table.fold("OBL-07");
    expect([...table.unfolded]).toEqual(["OBL-07/FR-07"]);
  });
});
