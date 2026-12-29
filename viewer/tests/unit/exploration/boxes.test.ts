import { describe, expect, it } from "vitest";
import {
  closedBoxes,
  nextLimit,
  SHOW_CLOSED_KEY,
  traceBoxes,
  type ElementBox,
} from "../../../src/lib/exploration/boxes";
import { close, EMPTY, topIds, visit, type Exploration } from "../../../src/lib/exploration/explorer";
import { cardRank } from "../../../src/lib/model/ids";
import { trace } from "../../../src/lib/model/trace";
import { boxesOf, graph, keys, world } from "../support/library";

const all = { accepts: () => true };

describe("boxes", () => {
  it("hangs each traced node from the one that led to it", () => {
    const steps = trace(graph, "OBL-07", { ...all, depth: 3, direction: "both" });
    const path = new Set(["OBL-07", "ADR-CARD-2", "FR-07"]);
    const boxes = traceBoxes(steps, visit(EMPTY, world, "FR-07"), { path, via: (step) => step.id });
    expect(boxes).toHaveLength(steps.size);
    expect(boxes.find((box) => box.type === "element" && box.id === "FR-07")).toMatchObject({
      key: "n:OBL-07/n:ADR-CARD-2/n:FR-07",
      open: true,
      current: true,
      lit: true,
      fade: 0,
    });
    // Without a path, what is further away is fainter.
    const plain = traceBoxes(steps, EMPTY, { path: new Set(), via: () => "" });
    for (const box of plain) if (box.type === "element") expect(box.fade).toBe(steps.get(box.id)?.depth);
    // A filter leaves what it asks for next to the start.
    const only = traceBoxes(steps, EMPTY, { path: new Set(), via: () => "", only: new Set(["FR-07"]) });
    expect(only.map((box) => box.key)).toEqual(["n:OBL-07", "n:FR-07"]);
  });

  it("puts folders first, then types, then instances", () => {
    const steps = trace(world.graph, "FR-07", { ...all, depth: 1, direction: "both" });
    const boxes = traceBoxes(steps, EMPTY, { path: new Set(), via: () => "" });
    const children = boxes.filter((box): box is ElementBox => box.type === "element" && box.parent === "n:FR-07");
    const ranks = children.map((box) => cardRank(box.id));
    expect(new Set(ranks)).toEqual(new Set([0, 1, 2]));
    expect(ranks).toEqual([...ranks].sort((a, b) => a - b));
  });

  it("lists more after the last one, in the same order", () => {
    const ids = [...world.elements.keys()].filter((id) => !/^[tf]:/.test(id));
    const many = [...ids, ...topIds(world, new Set(["types", "folders"]))];
    const more = (state: Exploration) =>
      boxesOf(state, many).find((box) => box.type === "action" && box.action === "more");
    const first = boxesOf(EMPTY, many).filter((box): box is ElementBox => box.type === "element");
    expect(first).toHaveLength(20);
    expect(more(EMPTY)).toMatchObject({
      action: "more",
      label: "Show more",
      last: first.at(-1)?.key,
      count: many.length - 20,
    });
    const next = nextLimit(EMPTY, "", 20);
    expect(keys(next, many).slice(0, 20)).toEqual(first.map((box) => box.key));
    expect(more(next)).toBeUndefined();
  });

  it("lists closed boxes without restoring them", () => {
    const closed = close(close(EMPTY, "AC-LOAN-1"), "FR-07");
    expect(keys(closed)).not.toContain("n:AC-LOAN-1");
    expect(closedBoxes(world, closed, false)).toMatchObject([
      { type: "action", action: "closed", key: SHOW_CLOSED_KEY, parent: "", count: 2, open: false },
    ]);
    const shown = closedBoxes(world, closed, true);
    expect(shown).toMatchObject([
      { type: "action", action: "closed", key: SHOW_CLOSED_KEY, parent: "", count: 2, open: true },
      { type: "element", id: "FR-07", parent: "", closed: true },
      { type: "element", id: "AC-LOAN-1", parent: "", closed: true },
    ]);
    expect(closedBoxes(world, EMPTY, true)).toEqual([]);
  });
});
