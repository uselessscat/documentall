import { describe, expect, it } from "vitest";
import { exploreBoxes, nextLimit, type ElementBox } from "../../src/lib/boxes";
import { fadeStep } from "../../src/lib/colors";
import { connections } from "../../src/lib/connections";
import { buildWorld, findStructures, pathId, holds, type Layer } from "../../src/lib/elements";
import { close, EMPTY, narrow, prune, shownGraph, topIds, rename, visit, type Exploration } from "../../src/lib/explorer";
import { applyFilters, filtersFromParams, matchingIds } from "../../src/lib/filters";
import { buildGraph, trace } from "../../src/lib/graph";
import { createSearch } from "../../src/lib/search";
import { library } from "./fixtures";

const bundle = library();
const graph = buildGraph(bundle);
const world = buildWorld(bundle, graph);
const FR = "t:library::fr";
const AC = "t:_std::docs::ac";
const LENDING = pathId("processes/lending");
const LOAN_FILE = pathId("processes/lending/BOOK-LOAN.dall");
const boxesOf = (state: Exploration, roots = topIds(world, state.layers)) => exploreBoxes(world, state, roots);
const keys = (state: Exploration, roots?: string[]) => boxesOf(state, roots).map((box) => box.key);
const start = visit(visit(EMPTY, world, FR, { key: FR }), world, "FR-07", { key: `${FR}/n:FR-07` });

describe("world", () => {
  it("holds types, nodes, folders and files in one graph", () => {
    expect(world.contents.get(FR)).toEqual([AC, "FR-07"]);
    expect(world.contents.get(pathId("processes"))).toEqual([LENDING]);
    expect(world.contents.get(LENDING)).toEqual([LOAN_FILE, pathId("processes/lending/BOOK-RETURN.dall")]);
    // Files define nodes, and also types.
    expect(world.contents.get(LOAN_FILE)).toEqual(["BOOK-LOAN"]);
    expect(world.contents.get(pathId("types/library.dall"))).toEqual([FR]);
    expect(world.elements.get(pathId("types/library.dall"))).toMatchObject({ detail: "Functional requirement", count: 1 });
    expect(world.tops.folders).toContain(pathId("types"));
    expect(world.elements.get(LENDING)).toMatchObject({ layer: "folders", name: "lending", count: 8 });
    expect(world.elements.get(FR)).toMatchObject({ layer: "types", name: "Functional requirement", count: 1 });
    expect(holds(world, pathId("processes"), "BOOK-LOAN")).toBe(true);
    expect(holds(world, "BOOK-LOAN", pathId("processes"))).toBe(false);
    expect(findStructures(world, "lendi").map(({ id }) => id)).toEqual([LENDING]);
    expect(findStructures(world, "book-l").map(({ id }) => id)).toEqual([LOAN_FILE]);
    // The semantic graph has no structure in it.
    expect(graph.order).toBe(bundle.nodes.length);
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

describe("exploration", () => {
  it("starts closed, with the elements nothing visible holds", () => {
    expect(keys(EMPTY)).toContain(FR);
    expect(keys(EMPTY)).toContain(pathId("requirements"));
    expect(keys(EMPTY)).not.toContain(`${FR}/n:FR-07`);
    const roots = (...layers: Layer[]) => topIds(world, new Set(layers));
    expect(roots("folders", "nodes").every((id) => id.startsWith("f:"))).toBe(true);
    expect(roots("types")).not.toContain(AC);
    expect(roots("nodes")).toContain("FR-07");
    expect(roots("nodes")).not.toContain("AC-LOAN-1");
    const shown = shownGraph(world, EMPTY, boxesOf(EMPTY), 100);
    expect(shown.nodes.sort()).toEqual(topIds(world, EMPTY.layers).sort());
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
    expect(boxesOf(folder).find((box) => box.key === FR)).toMatchObject({ open: true, fade: 1 });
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
    expect(shownGraph(world, closed, boxesOf(closed), 100).nodes).not.toContain("FR-07");
    expect(close(start, FR).places.get("FR-07")).toBe("n:FR-07");
    // Opening it again brings it back.
    expect(visit(closed, world, "FR-07").closed.size).toBe(0);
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
      return matchingIds(world, filters, applyFilters(bundle, createSearch(bundle), filters), state.layers);
    };
    // Nested nodes too, even when a type or their parent is open.
    const asked = roots("kind=_std::docs::ac", start);
    expect(asked).toEqual([AC, "AC-LOAN-1", "AC-LOAN-2"]);
    expect(keys(start, asked).slice(0, 3)).toEqual([AC, "n:AC-LOAN-1", "n:AC-LOAN-2"]);
    expect(shownGraph(world, EMPTY, boxesOf(EMPTY, asked), 100).nodes.sort()).toEqual(asked.toSorted());
    expect(roots("folder=processes")[0]).toBe(pathId("processes"));
    // A file goes after the node it is named after.
    expect(roots("q=EV-LOAN-1").at(-1)).toBe(pathId("events/EV-LOAN-1.dall"));
    const only = { ...EMPTY, layers: new Set<Layer>(["types"]) };
    expect(roots("q=card", only)).toContain(FR);
    // An open card moves to the first column with its own below it.
    const seated = keys(visit(start, world, "ADR-CARD-2"), ["FR-07"]);
    expect(seated).toEqual(expect.arrayContaining(["n:FR-07", "n:FR-07/n:ADR-CARD-2"]));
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

  it("lists more after the last one, in the same order", () => {
    const ids = [...world.elements.keys()].filter((id) => !/^[tf]:/.test(id));
    const many = [...ids, ...topIds(world, new Set(["types", "folders"]))];
    const more = (state: Exploration) => boxesOf(state, many).find((box) => box.type === "more");
    const first = boxesOf(EMPTY, many).filter((box): box is ElementBox => box.type === "element");
    expect(first).toHaveLength(20);
    expect(more(EMPTY)).toMatchObject({ last: first.at(-1)?.key, left: many.length - 20 });
    const next = nextLimit(EMPTY, "", 20);
    expect(keys(next, many).slice(0, 20)).toEqual(first.map((box) => box.key));
    expect(more(next)).toBeUndefined();
  });

  it("shows what was opened aged, with the neighbors of unfolded ones, and capped", () => {
    const two = visit(start, world, "ADR-CARD-2");
    const shown = shownGraph(world, two, boxesOf(two), 100);
    expect([...shown.ages]).toEqual([["ADR-CARD-2", 0], ["FR-07", 1], [FR, 2]]);
    // Neighbors do not age with the element that brought them.
    expect(shown.nodes).toEqual(expect.arrayContaining(["OBL-07", "AC-LOAN-1", pathId("requirements/FR-07.dall")]));
    const folded = { ...two, folded: new Set(["FR-07"]) };
    expect(shownGraph(world, folded, boxesOf(folded), 100).nodes).not.toContain("AC-LOAN-1");
    expect(shownGraph(world, two, boxesOf(two), 3)).toMatchObject({ truncated: true });
  });

  it("forgets elements that no longer exist", () => {
    const elements = new Map([...world.elements].filter(([id]) => id !== "FR-07"));
    const next = prune(visit(start, world, "ADR-CARD-2"), { ...world, elements });
    expect(next.history).toEqual(["ADR-CARD-2", FR]);
    expect(next.closed.size).toBe(0);
  });
});

it("fades slowly: five levels of three visits", () => {
  expect([0, 1, 3, 4, 6, 7, 9, 10, 12, 13, 99].map(fadeStep)).toEqual([0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5]);
});

it("summarizes relations by type", () => {
  const contained = connections(bundle, graph).find(
    (item) => item.from === "library::fr" && item.to === "_std::docs::ac",
  );
  expect(contained).toMatchObject({ names: ["contains"], fromTotal: 1, fromMissing: [], toMissing: [] });
  const satisfied = connections(bundle, graph).find((item) => item.from === "_std::docs::adr" && item.to === "_std::docs::obligation");
  expect(satisfied?.fromMissing).toEqual(["ADR-CARD-1"]);
});

it("follows a renamed node wherever it is mentioned", () => {
  const key = "t:library::fr/n:FR-07";
  const state = {
    ...EMPTY,
    places: new Map([["FR-07", key], ["AC-1", `${key}/n:AC-1`]]),
    history: ["AC-1", "FR-07"],
    folded: new Set(["FR-07"]),
    limits: new Map([[key, 40]]),
  };
  const next = rename(state, new Map([["FR-07", "FR-08"]]));
  expect([...next.places]).toEqual([["FR-08", "t:library::fr/n:FR-08"], ["AC-1", "t:library::fr/n:FR-08/n:AC-1"]]);
  expect(next.history).toEqual(["AC-1", "FR-08"]);
  expect([...next.folded, ...next.limits.keys()]).toEqual(["FR-08", "t:library::fr/n:FR-08"]);
  expect(rename(state, new Map())).toBe(state);
});
