import { describe, expect, it } from "vitest";
import { backlinks, fieldGroups, references } from "../../../src/lib/presentation/node";
import { typeOf, withMention } from "../support/fixtures";
import { bundle, node } from "../support/library";

describe("card of a node", () => {
  it("groups relations from both sides", () => {
    expect(references(bundle, "FR-07")).toEqual([
      { label: "constrained_by", hint: "relates", ids: ["ADR-CARD-2"] },
      { label: "derives_from", hint: "", ids: ["BOOK-LOAN"] },
    ]);
    expect(backlinks(bundle, "OBL-07")).toMatchObject([
      { label: "relates as satisfies (incoming)", ids: ["ADR-CARD-2"] },
    ]);
  });

  it("lists the nodes named in prose as outgoing mentions", () => {
    expect(references(withMention("FR-07", "statement", "OBL-07"), "FR-07")).toContainEqual({
      label: "mention",
      hint: "free text",
      ids: ["OBL-07"],
    });
  });

  it("keeps the fields in the order of their type, without references", () => {
    const keys = fieldGroups(node("FR-07"), typeOf(bundle, "FR-07")).map(([key]) => key);
    const declared = Object.keys(typeOf(bundle, "FR-07").fields);
    expect(declared[0]).toBe("title");
    expect(keys).toEqual(declared.filter((key) => keys.includes(key)));
    expect(keys).toContain("title");
    expect(keys).not.toContain("derives_from");
    expect(new Set(keys).size).toBe(keys.length);
  });
});
