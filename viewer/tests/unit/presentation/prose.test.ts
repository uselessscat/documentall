import { describe, expect, it } from "vitest";
import { parseInline, parseProse } from "../../../src/lib/presentation/prose";

const isNode = (id: string) => id === "FR-07";

describe("prose", () => {
  it("links known mentions and leaves the rest as text", () => {
    expect(parseInline("See @FR-07. Not @NOPE", isNode)).toEqual([
      { type: "text", text: "See " },
      { type: "mention", id: "FR-07" },
      { type: "text", text: ". Not @NOPE" },
    ]);
  });

  it("never produces markup or unsafe links", () => {
    expect(parseInline("<b>x</b> javascript:alert(1)", isNode)).toEqual([
      { type: "text", text: "<b>x</b> javascript:alert(1)" },
    ]);
  });

  it("reads headings, lists, code and paragraphs", () => {
    const blocks = parseProse("# Title\n\ntext\n\n- a\n- b\n\n1. c\n\n```\n@FR-07\n```", isNode);
    expect(blocks.map((block) => block.type)).toEqual(["heading", "paragraph", "list", "list", "code"]);
    expect(blocks[4]).toEqual({ type: "code", text: "@FR-07" });
  });
});
