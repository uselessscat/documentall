import { describe, expect, it } from "vitest";
import { createSearch } from "../../../src/lib/search/search";
import { library } from "../support/fixtures";

describe("search", () => {
  it("puts literal ID matches first and tolerates typos in text", () => {
    const search = createSearch(library());
    expect(search("@fr-07")[0]?.id).toBe("FR-07");
    expect(search("libary card").map((node) => node.id)).toContain("FR-07");
    expect(search("zzzzzz")).toEqual([]);
  });
});
