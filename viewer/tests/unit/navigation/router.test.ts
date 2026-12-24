import { describe, expect, it } from "vitest";
import {
  isDefaultAddress,
  nodeHref,
  parseHash,
  renamedHref,
  viewHref,
} from "../../../src/lib/navigation/router";

describe("routes", () => {
  it("round-trips IDs and parameters", () => {
    const route = parseHash(nodeHref("A/B ?&", { side: ["X", "Y"] }));
    expect(route).toMatchObject({ name: "node", id: "A/B ?&" });
    expect(route.params.getAll("side")).toEqual(["X", "Y"]);
    expect(parseHash(viewHref("table", { sort: "id" }))).toMatchObject({ name: "view", view: "table" });
  });

  it("falls back to the default view", () => {
    for (const hash of ["", "#/view/nope", "#/view/sources", "#/n/%E0%A4%A", "#junk"]) {
      expect(parseHash(hash)).toMatchObject({ name: "view", view: "explore" });
    }
  });

  it("recognizes the landing address", () => {
    for (const hash of ["", "#", "#/"]) {
      expect(isDefaultAddress(hash), hash).toBe(true);
    }
    for (const hash of ["#/n/FR-07", "#/view/table", "#/view/explore", "#/view/explore?q=x", "#junk"]) {
      expect(isDefaultAddress(hash), hash).toBe(false);
    }
  });

  it("follows renamed nodes, keeping the other parameters", () => {
    const names = new Map([["A", "B"]]);
    expect(renamedHref(parseHash("#/n/A?q=x"), names)).toBe("#/n/B?q=x");
    expect(renamedHref(parseHash("#/view/trace?from=A&to=C&depth=2"), names)).toBe("#/view/trace?from=B&to=C&depth=2");
    expect(renamedHref(parseHash("#/view/table?q=x&open=A"), names)).toBe("#/view/table?q=x&open=B");
    expect(renamedHref(parseHash("#/n/C"), names)).toBeNull();
    expect(renamedHref(parseHash("#/view/table?q=A"), names)).toBeNull();
  });
});
