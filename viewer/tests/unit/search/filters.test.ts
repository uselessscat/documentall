import { describe, expect, it } from "vitest";
import {
  applyFilters,
  facets,
  filterParams,
  filtersFromParams,
  findOptions,
  matchingIds,
  shownIds,
} from "../../../src/lib/search/filters";
import { createSearch } from "../../../src/lib/search/search";
import { LAYERS, type Layer } from "../../../src/lib/model/ids";
import { buildGraph } from "../../../src/lib/model/graph";
import { buildWorld } from "../../../src/lib/model/world";
import { library, withMention } from "../support/fixtures";
import { world } from "../support/library";

describe("filters", () => {
  it("matches any value of a facet and every facet", () => {
    const bundle = library();
    const search = createSearch(bundle);
    const ids = (query: string) =>
      applyFilters(bundle, search, filtersFromParams(new URLSearchParams(query))).map((node) => node.id);
    expect(ids("kind=library::fr&kind=_std::docs::adr").sort()).toEqual(["ADR-CARD-1", "ADR-CARD-2", "FR-07"]);
    expect(ids("kind=library::fr&attention=nothing")).toEqual([]);
    // `library::fr` is composed from the standard type.
    expect(ids("kind=_std::docs::fr")).toEqual(["FR-07"]);
    expect(facets(bundle).map((facet) => facet.key)).toEqual(["kind", "field"]);
  });

  it("asks for a field by its name, whatever the type", () => {
    const bundle = library();
    const search = createSearch(bundle);
    const asked = (query: string) => {
      const filters = filtersFromParams(new URLSearchParams(query));
      const matches = applyFilters(bundle, search, filters);
      return {
        ids: matches.map(({ id }) => id).sort(),
        shown: shownIds(world, filters, matches, new Set<Layer>(LAYERS)).sort(),
      };
    };
    const owned = bundle.nodes.filter(({ fields }) => fields.some(({ field }) => field === "owner"));
    expect(new Set(owned.map(({ type }) => type)).size).toBeGreaterThan(1);
    expect(asked("field=owner").ids).toEqual(owned.map(({ id }) => id).sort());
    // Every document that fills it in is listed with its type, file and neighbors.
    expect(asked("field=owner").shown).toEqual(
      expect.arrayContaining([
        ...asked("field=owner").ids,
        "t:_std::docs::process",
        "f:processes%2Flending%2FBOOK-LOAN.dall",
        "BOOK-LOAN.CHECK-1",
      ]),
    );
    expect(asked("field=owner").shown).not.toContain("ADR-CARD-2");
    // Without context (Traceability), only the documents that fill it in are kept.
    const filters = filtersFromParams(new URLSearchParams("field=owner"));
    const matches = applyFilters(bundle, search, filters);
    expect(matchingIds(world, filters, matches, new Set<Layer>(LAYERS)).sort()).toEqual(asked("field=owner").ids);
    // Without the Nodes layer, their types and files stand for them.
    expect(matchingIds(world, filters, matches, new Set<Layer>(["types"]))).toEqual(
      expect.arrayContaining(["t:_std::docs::process", "t:_std::docs::activity"]),
    );
    expect(matchingIds(world, filters, matches, new Set<Layer>(["types"]))).not.toContain("BOOK-LOAN");
    expect(matchingIds(world, filters, matches, new Set<Layer>(["folders"]))).toEqual(
      expect.arrayContaining(["f:processes%2Flending%2FBOOK-LOAN.dall"]),
    );
    // With a type, both are required.
    const [first] = owned;
    if (!first) throw new Error("no owner");
    expect(asked(`field=owner&kind=${first.type}`).ids).toEqual(
      owned
        .filter(({ type }) => type === first.type)
        .map(({ id }) => id)
        .sort(),
    );
    expect(asked("field=nope").ids).toEqual([]);
  });

  it("brings around each match its type, file, neighbors, references and mentions", () => {
    const mentioned = withMention("FR-07", "statement", "OBL-07");
    const mentionedWorld = buildWorld(mentioned, buildGraph(mentioned));
    const search = createSearch(mentioned);
    const filters = filtersFromParams(new URLSearchParams("q=FR-07"));
    const matches = applyFilters(mentioned, search, filters);
    const all = new Set<Layer>(LAYERS);
    const shown = shownIds(mentionedWorld, filters, matches, all);
    // The match, its type and file, its children, its references and its mention.
    expect(shown).toEqual(
      expect.arrayContaining([
        "FR-07",
        "t:library::fr",
        "f:requirements%2FFR-07.dall",
        "AC-LOAN-1",
        "AC-LOAN-2",
        "BOOK-LOAN",
        "ADR-CARD-2",
        "OBL-07",
      ]),
    );
    // Traceability's filter keeps only the matches and named structures.
    expect(matchingIds(mentionedWorld, filters, matches, all)).not.toContain("AC-LOAN-1");
    // Only one hop: what belongs to a neighbor is left out.
    expect(shown).not.toContain("t:_std::docs::activity");
    expect(shown).not.toContain("f:legal%2FLEGAL-LOAN.dall");
    // Layers still decide what is shown.
    expect(shownIds(mentionedWorld, filters, matches, new Set<Layer>(["nodes"]))).not.toContain("t:library::fr");
    expect(shownIds(mentionedWorld, filters, matches, new Set<Layer>(["nodes"]))).not.toContain(
      "f:requirements%2FFR-07.dall",
    );
    expect(shownIds(mentionedWorld, filters, matches, new Set<Layer>(["types"]))).not.toContain("FR-07");
    // Without the Nodes layer, the type and file stand for the match.
    expect(shownIds(mentionedWorld, filters, matches, new Set<Layer>(["types"]))).toContain("t:library::fr");
    expect(shownIds(mentionedWorld, filters, matches, new Set<Layer>(["folders"]))).toContain(
      "f:requirements%2FFR-07.dall",
    );
  });

  it("finds the options of a facet by what is read in them or by their name", () => {
    const [kind, field] = facets(library());
    if (!kind || !field) throw new Error("no facet");
    const labels = (...asked: Parameters<typeof findOptions>) => findOptions(...asked).map(({ label }) => label);
    expect(labels(kind, "architecture")).toEqual(["Architecture decision"]);
    expect(labels(kind, "library::fr")).toEqual(["Functional requirement"]);
    // One option for each name, with the documents of every type.
    expect(field.options.filter(({ value }) => value === "title")).toEqual([
      { value: "title", label: "title", hint: "", count: 14 },
    ]);
    expect(labels(field, "derives_from")).toEqual(["derives from"]);
    expect(labels(field, "sta")).toEqual(["statement", "status"]);
    expect(labels(field, "sta", ["status"])).toEqual(["status", "statement"]);
    expect(labels(field, "nothing like this")).toEqual([]);
  });

  it("filters only by what every model has", () => {
    const bundle = library();
    expect(
      facets(bundle)
        .map((facet) => facet.key)
        .filter((key) => key.startsWith("f.")),
    ).toEqual([]);
    const params = new URLSearchParams("kind=library::fr&f.status=nope&from=X");
    const filters = filtersFromParams(params);
    expect(Object.keys(filters.values)).toEqual(["kind"]);
    expect(applyFilters(bundle, createSearch(bundle), filters).map((node) => node.id)).toEqual(["FR-07"]);
  });

  it("leaves out what has only some of the words", () => {
    const bundle = library();
    const search = createSearch(bundle);
    const filters = filtersFromParams(new URLSearchParams("q=AC-LOAN"));
    expect(search("AC-LOAN").map(({ node }) => node.id)).toContain("BOOK-LOAN");
    expect(applyFilters(bundle, search, filters).map((node) => node.id)).toEqual(["AC-LOAN-1", "AC-LOAN-2"]);
  });

  it("takes only the filters of an address to another", () => {
    expect(filterParams(new URLSearchParams("q=loan&kind=a&kind=b&from=X&sort=id"))).toEqual({
      q: ["loan"],
      kind: ["a", "b"],
    });
    expect(filterParams(new URLSearchParams("from=X"))).toEqual({});
  });
});
