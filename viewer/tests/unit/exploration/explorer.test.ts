import { describe, expect, it } from "vitest";
import {
  close,
  EMPTY,
  narrow,
  prune,
  rename,
  restore,
  restoreAll,
  topIds,
  visit,
  type Exploration,
} from "../../../src/lib/exploration/explorer";
import { shownGraph } from "../../../src/lib/exploration/surroundings";
import { exploreBoxes } from "../../../src/lib/exploration/boxes";
import { pathId, type Layer } from "../../../src/lib/model/ids";
import { applyFilters, filtersFromParams, shownIds } from "../../../src/lib/search/filters";
import { createSearch } from "../../../src/lib/search/search";
import { AC, boxesOf, bundle, FR, keys, LENDING, LOAN_FILE, start, world } from "../support/library";

describe("explorer", () => {
  it("starts closed, with the elements nothing visible holds", () => {
    expect(keys(EMPTY)).toContain(FR);
    expect(keys(EMPTY)).toContain(pathId("requirements"));
    expect(keys(EMPTY)).not.toContain(`${FR}/n:FR-07`);
    const roots = (...layers: Layer[]) => topIds(world, new Set(layers));
    const both = roots("folders", "types");
    expect(both.some((id) => id.startsWith("f:"))).toBe(true);
    expect(both.some((id) => id.startsWith("t:"))).toBe(true);
    expect(both.findLastIndex((id) => id.startsWith("f:"))).toBeLessThan(both.findIndex((id) => id.startsWith("t:")));
    expect(roots("folders", "nodes").every((id) => id.startsWith("f:"))).toBe(true);
    expect(roots("types")).not.toContain(AC);
    expect(roots("nodes")).toContain("FR-07");
    expect(roots("nodes")).not.toContain("AC-LOAN-1");
    const shown = shownGraph(world, EMPTY, boxesOf(EMPTY), 100);
    expect(shown.nodes).toEqual(expect.arrayContaining(topIds(world, EMPTY.layers)));
    expect(shown.nodes).not.toContain("FR-07");
    const standardFR = "t:_std::docs::fr";
    expect(shown.nodes).toEqual(expect.arrayContaining([standardFR, AC]));
    expect(shown.edges).toContain(JSON.stringify([FR, "composes", standardFR]));
    expect(shown.edges).toContain(JSON.stringify([standardFR, "child", AC]));
    const closed = close(EMPTY, standardFR);
    expect(shownGraph(world, closed, boxesOf(closed), 100).nodes).not.toContain(standardFR);
    expect(shownGraph(world, EMPTY, boxesOf(EMPTY, [FR]), 100, "listed").nodes).toEqual([FR]);
  });

  it("expands folders and files one by one, like everything else", () => {
    const root = pathId("processes");
    expect(keys(EMPTY).filter((key) => key.includes("/"))).toEqual([]);
    const one = visit(EMPTY, world, root, { key: root });
    expect(keys(one)).toContain(`${root}/${LENDING}`);
    expect(keys(one)).not.toContain(`${root}/${LENDING}/${LOAN_FILE}`);
    const two = visit(one, world, LENDING);
    expect(keys(two)).toContain(`${root}/${LENDING}/${LOAN_FILE}`);
    expect(keys(visit(two, world, LOAN_FILE))).toContain(`${root}/${LENDING}/${LOAN_FILE}/n:BOOK-LOAN`);
  });

  it("opens types and folders as it opens nodes", () => {
    const type = visit(EMPTY, world, FR, { key: FR });
    expect(boxesOf(type).find((box) => box.key === FR)).toMatchObject({ open: true, current: true });
    expect(keys(type)).toEqual(expect.arrayContaining([`${FR}/${AC}`, `${FR}/n:FR-07`]));
    const folder = visit(type, world, pathId("processes"), { key: pathId("processes") });
    expect(keys(folder)).toContain(`${pathId("processes")}/${LENDING}`);
    expect(boxesOf(folder).find((box) => box.key === FR)).toMatchObject({ open: true, current: false });
  });

  it("hangs an element from its origin, else from an open neighbor, else alone", () => {
    const at = (state: Exploration, id: string) => state.places.get(id);
    expect(at(visit(start, world, "OBL-07", { from: "FR-07" }), "OBL-07")).toBe(`${FR}/n:FR-07/n:OBL-07`);
    expect(at(visit(start, world, "ADR-CARD-2"), "ADR-CARD-2")).toBe(`${FR}/n:FR-07/n:ADR-CARD-2`);
    expect(at(visit(EMPTY, world, "EV-LOAN-1"), "EV-LOAN-1")).toBe("n:EV-LOAN-1");
  });

  it("opens what holds a card in its own place", () => {
    const child = visit(EMPTY, world, "AC-LOAN-1");
    expect(visit(child, world, "FR-07", { from: "AC-LOAN-1" }).places.get("FR-07")).toBe(`${FR}/n:FR-07`);
    expect(visit(child, world, FR, { from: "AC-LOAN-1" }).places.get(FR)).toBe(FR);
    const inTree = `${pathId("processes")}/${LENDING}`;
    expect(visit(child, world, LENDING).places.get(LENDING)).toBe(inTree);
    const hidden = { ...child, layers: new Set<Layer>(["nodes"]) };
    expect(visit(hidden, world, LENDING).places.get(LENDING)).toBe(inTree);
    const process = visit(EMPTY, world, "BOOK-LOAN");
    expect(visit(process, world, LOAN_FILE, { from: "BOOK-LOAN" }).places.get(LOAN_FILE)).toBe(
      `${pathId("processes")}/${LENDING}/${LOAN_FILE}`,
    );
  });

  it("keeps one place per element and moves revisits to the front", () => {
    const again = visit(visit(start, world, "ADR-CARD-2"), world, "FR-07", { key: "n:FR-07" });
    expect(again.places.get("FR-07")).toBe(`${FR}/n:FR-07`);
    expect(again.history).toEqual(["FR-07", "ADR-CARD-2", FR]);
  });

  it("closing an element keeps what was opened from it", () => {
    const three = visit(visit(start, world, "ADR-CARD-2"), world, "OBL-07");
    const closed = close(three, "FR-07");
    expect(closed.places.get("ADR-CARD-2")).toBe("n:ADR-CARD-2");
    expect(closed.places.get("OBL-07")).toBe("n:ADR-CARD-2/n:OBL-07");
    expect(closed.history).toEqual(three.history);
    expect(shownGraph(world, closed, boxesOf(closed), 100).nodes).not.toContain("FR-07");
    expect(close(start, FR).places.get("FR-07")).toBe("n:FR-07");
    // Opening it again brings it back.
    expect(visit(closed, world, "FR-07").closed.size).toBe(0);
    // Restoring it brings it back as a plain box, without opening it again.
    const back = restore(closed, "FR-07");
    expect(back.closed.size).toBe(0);
    expect(back.places.has("FR-07")).toBe(false);
    expect(back.history).toEqual(closed.history);
    expect(restore(back, "FR-07")).toBe(back);
    // The same for all closed elements at once.
    const all = restoreAll(close(visit(start, world, "ADR-CARD-2"), "FR-07"));
    expect(all.closed.size).toBe(0);
    expect(all.places.has("FR-07")).toBe(false);
    expect(restoreAll(EMPTY)).toBe(EMPTY);
  });

  it("hides layers without forgetting what was open in them", () => {
    const hidden = { ...start, layers: new Set<Layer>(["nodes"]) };
    expect(keys(hidden)).toContain("n:FR-07");
    expect(keys(hidden).some((key) => /[tf]:/.test(key))).toBe(false);
    expect(shownGraph(world, hidden, boxesOf(hidden), 100).nodes.some((id) => /^[tf]:/.test(id))).toBe(false);
    expect(keys({ ...hidden, layers: EMPTY.layers })).toContain(`${FR}/n:FR-07`);
    // Going to something hidden shows its layer.
    expect(visit(hidden, world, FR).layers.has("types")).toBe(true);
  });

  it("leaves what a filter asks for in the first column", () => {
    const roots = (query: string, state = EMPTY) => {
      const filters = filtersFromParams(new URLSearchParams(query));
      return shownIds(world, filters, applyFilters(bundle, createSearch(bundle), filters), state.layers);
    };
    // Nested nodes too, even when a type or their parent is open; each one
    // brings its type, file, parent, children, references and mentions.
    const asked = roots("kind=_std::docs::ac", start);
    expect(asked).toEqual([AC, "AC-LOAN-1", "AC-LOAN-2", "FR-07", pathId("requirements/FR-07.dall")]);
    expect(keys(start, asked).slice(0, 3)).toEqual([AC, "n:AC-LOAN-1", "n:AC-LOAN-2"]);
    const graph = shownGraph(world, EMPTY, boxesOf(EMPTY, asked), 100, "filtered");
    expect(graph.nodes.sort()).toEqual(asked.toSorted());
    const ends = graph.edges.map((key) => [world.graph.source(key), world.graph.target(key)] as string[]);
    expect(ends).toEqual(
      expect.arrayContaining([
        [AC, "AC-LOAN-1"],
        ["FR-07", "AC-LOAN-1"],
      ]),
    );
    expect(roots("q=processes")).toContain(pathId("processes"));
    // What a filter leaves in the first column also puts folders before types.
    const filtered = roots("q=e");
    const folder = filtered.findIndex((id) => id.startsWith("f:") && !id.endsWith(".dall"));
    expect(folder).toBeGreaterThanOrEqual(0);
    expect(filtered.findIndex((id) => id.startsWith("t:"))).toBeGreaterThan(folder);
    // A file goes after the node it is named after.
    expect(roots("q=EV-LOAN-1").at(-1)).toBe(pathId("events/EV-LOAN-1.dall"));
    const only = { ...EMPTY, layers: new Set<Layer>(["types"]) };
    expect(roots("q=card", only)).toContain(FR);
    // An open card moves to the first column with its own below it.
    const seated = keys(visit(start, world, "ADR-CARD-2"), ["FR-07"]);
    expect(seated).toEqual(expect.arrayContaining(["n:FR-07", "n:FR-07/n:ADR-CARD-2"]));
    // A context parent left open does not bring its other children (two hops away).
    const parentOpen = visit(EMPTY, world, "BOOK-LOAN");
    const check = roots("q=BOOK-LOAN.CHECK-1", parentOpen);
    expect(check).toEqual(expect.arrayContaining(["BOOK-LOAN.CHECK-1", "BOOK-LOAN"]));
    const narrowState = narrow(parentOpen, check, parentOpen.visits);
    const narrowBoxes = exploreBoxes(world, narrowState, check, new Set(check));
    const narrowGraph = shownGraph(world, narrowState, narrowBoxes, 100, "filtered");
    expect(narrowGraph.nodes).toEqual(expect.arrayContaining(["BOOK-LOAN.CHECK-1", "BOOK-LOAN"]));
    expect(narrowGraph.nodes).not.toContain("BOOK-LOAN.METRIC-1");
    expect(narrowGraph.nodes).not.toContain("BOOK-LOAN.BOUNDARY-1");
  });

  it("sets aside what was open before filtering", () => {
    const asked = ["OBL-07"];
    const narrowed = narrow(start, asked, start.visits);
    expect(keys(narrowed, asked)).toEqual(["n:OBL-07"]);
    const later = visit(start, world, "OBL-07", { key: "n:OBL-07" });
    expect(keys(narrow(later, asked, start.visits), asked)[0]).toBe("n:OBL-07");
    // Opened from a link or a search meanwhile, it is there.
    const searched = visit(later, world, "EV-LOAN-1");
    expect(keys(narrow(searched, asked, start.visits), asked)).toContain("n:EV-LOAN-1");
    expect(keys(narrow(searched, asked, start.visits), asked)).not.toContain(FR);
  });

  it("forgets elements that no longer exist", () => {
    const elements = new Map([...world.elements].filter(([id]) => id !== "FR-07"));
    const next = prune(visit(start, world, "ADR-CARD-2"), { ...world, elements });
    expect(next.history).toEqual(["ADR-CARD-2", FR]);
    expect(next.closed.size).toBe(0);
  });

  it("follows a renamed node wherever it is mentioned", () => {
    const key = "t:library::fr/n:FR-07";
    const state = {
      ...EMPTY,
      places: new Map([
        ["FR-07", key],
        ["AC-1", `${key}/n:AC-1`],
      ]),
      history: ["AC-1", "FR-07"],
      folded: new Set(["FR-07"]),
      limits: new Map([[key, 40]]),
    };
    const next = rename(state, new Map([["FR-07", "FR-08"]]));
    expect([...next.places]).toEqual([
      ["FR-08", "t:library::fr/n:FR-08"],
      ["AC-1", "t:library::fr/n:FR-08/n:AC-1"],
    ]);
    expect(next.history).toEqual(["AC-1", "FR-08"]);
    expect([...next.folded, ...next.limits.keys()]).toEqual(["FR-08", "t:library::fr/n:FR-08"]);
    expect(rename(state, new Map())).toBe(state);
  });
});
