import { describe, expect, it } from "vitest";
import { applyFilters, facets, filterParams, filtersFromParams } from "../../../src/lib/search/filters";
import { createSearch } from "../../../src/lib/search/search";
import { library } from "../support/fixtures";

describe("filters", () => {
  it("matches any value of a facet and every facet", () => {
    const bundle = library();
    const search = createSearch(bundle);
    const ids = (query: string) =>
      applyFilters(bundle, search, filtersFromParams(new URLSearchParams(query))).map((node) => node.id);
    expect(ids("kind=library::fr&kind=_std::docs::adr").sort()).toEqual(["ADR-CARD-1", "ADR-CARD-2", "FR-07"]);
    expect(ids("kind=library::fr&folder=decisions")).toEqual([]);
    // `library::fr` is composed from the standard type.
    expect(ids("kind=_std::docs::fr")).toEqual(["FR-07"]);
    expect(facets(bundle).map((facet) => facet.key)).toEqual(["kind", "folder"]);
  });

  it("filters only by what every model has", () => {
    const bundle = library();
    expect(facets(bundle).map((facet) => facet.key).filter((key) => key.startsWith("f."))).toEqual([]);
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
    expect(filterParams(new URLSearchParams("q=loan&kind=a&kind=b&from=X&sort=id"))).toEqual({ q: ["loan"], kind: ["a", "b"] });
    expect(filterParams(new URLSearchParams("from=X"))).toEqual({});
  });
});
