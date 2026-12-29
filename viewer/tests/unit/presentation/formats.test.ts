import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import type { Block, FormatStrategy } from "../../../src/lib/presentation/formats/format";
import { formats } from "../../../src/lib/presentation/formats/index";
import { parseInline } from "../../../src/lib/presentation/formats/inline";
import { markdown } from "../../../src/lib/presentation/formats/markdown";
import { FormatRegistry } from "../../../src/lib/presentation/formats/registry";
import { text } from "../../../src/lib/presentation/formats/text";

const context = { isNode: (id: string) => id === "FR-07" };
const read = (value: string, format?: string) => formats.get(format).parse(value, context);
const types = (blocks: Block[]) => blocks.map((block) => block.type);

/** Raw text of the prose values of a field in a document of this repository. */
function documented(file: string, field: string): string[] {
  const source = readFileSync(new URL(`../../../../docs/${file}`, import.meta.url), "utf8");
  const values = source.matchAll(new RegExp(`^  ${field}: (\`{3,})\\n([\\s\\S]*?)^\\1$`, "gm"));
  return [...values].map((match) => match[2] ?? "");
}

describe("registry", () => {
  it("reads Markdown by default and shows unknown formats as text", () => {
    expect(formats.get(undefined).id).toBe("markdown");
    expect(formats.get("code").id).toBe("code");
    expect(formats.get("from-a-newer-version").id).toBe("text");
  });

  it("takes new strategies without other changes, once per name", () => {
    const shout: FormatStrategy = {
      id: "shout",
      monospace: false,
      parse: (value) => [{ type: "paragraph", inline: [{ type: "text", text: value.toUpperCase() }] }],
    };
    const registry = new FormatRegistry(markdown, text);
    registry.register(shout);
    expect(registry.get("shout").parse("hey", context)).toEqual([
      { type: "paragraph", inline: [{ type: "text", text: "HEY" }] },
    ]);
    expect(() => registry.register(shout)).toThrow("already registered");
  });
});

describe("one-line values", () => {
  it("links known mentions and leaves the rest as text", () => {
    expect(parseInline("See @FR-07. Not @NOPE", context)).toEqual([
      { type: "text", text: "See " },
      { type: "mention", id: "FR-07" },
      { type: "text", text: ". Not @NOPE" },
    ]);
  });

  it("does not read globs as emphasis", () => {
    expect(parseInline("src/*.rs, lib/*.ts", context)).toEqual([{ type: "text", text: "src/*.rs, lib/*.ts" }]);
  });
});

describe("text and code", () => {
  it("keep marks and spaces", () => {
    expect(read("# a\n  *b* @FR-07\n", "text")).toEqual([
      {
        type: "verbatim",
        inline: [
          { type: "text", text: "# a\n  *b* " },
          { type: "mention", id: "FR-07" },
        ],
      },
    ]);
    expect(read("# a\n  *b* @FR-07\n", "code")).toEqual([{ type: "code", language: "", text: "# a\n  *b* @FR-07" }]);
  });
});

describe("markdown", () => {
  it("reads blocks", () => {
    const blocks = read(
      "## Title\n\ntext\n\n- a\n  - b\n\n3. c\n\n- [x] done\n\n> quote\n\n| a | b |\n|---|--:|\n| 1 | 2 |\n\n---\n\n```bash\n@FR-07\n```",
    );
    expect(types(blocks)).toEqual(["heading", "paragraph", "list", "list", "list", "quote", "table", "rule", "code"]);
    expect(blocks[0]).toMatchObject({ level: 2 });
    expect(blocks[2]).toMatchObject({ items: [{ blocks: [{ type: "paragraph" }, { type: "list" }] }] });
    expect(blocks[3]).toMatchObject({ ordered: true, start: 3 });
    expect(blocks[4]).toMatchObject({ items: [{ checked: true }] });
    expect(blocks[6]).toMatchObject({ align: [null, "right"], rows: [[[{ text: "1" }], [{ text: "2" }]]] });
    expect(blocks[8]).toEqual({ type: "code", language: "bash", text: "@FR-07" });
  });

  it("reads marks, mentions and links inside each other", () => {
    expect(read("*a* **b @FR-07** `` c ` d `` [e](https://x.test) https://y.test.")).toEqual([
      {
        type: "paragraph",
        inline: [
          { type: "em", inline: [{ type: "text", text: "a" }] },
          { type: "text", text: " " },
          {
            type: "strong",
            inline: [
              { type: "text", text: "b " },
              { type: "mention", id: "FR-07" },
            ],
          },
          { type: "text", text: " " },
          { type: "code", text: "c ` d" },
          { type: "text", text: " " },
          { type: "link", href: "https://x.test", inline: [{ type: "text", text: "e" }] },
          { type: "text", text: " " },
          { type: "link", href: "https://y.test", inline: [{ type: "text", text: "https://y.test" }] },
          { type: "text", text: "." },
        ],
      },
    ]);
  });

  it("resolves relative links and images that name assets", () => {
    const withAssets = {
      ...context,
      asset: (target: string) =>
        target === "pic.svg"
          ? { url: "assets/pic.svg", image: true }
          : target === "file.txt"
            ? { url: "assets/file.txt", image: false }
            : undefined,
    };
    expect(
      markdown.parse("[Picture](pic.svg) ![Pic](pic.svg) [File](file.txt) [Missing](nope.txt)", withAssets),
    ).toEqual([
      {
        type: "paragraph",
        inline: [
          { type: "link", href: "assets/pic.svg", inline: [{ type: "text", text: "Picture" }] },
          { type: "text", text: " " },
          { type: "image", src: "assets/pic.svg", alt: "Pic" },
          { type: "text", text: " " },
          { type: "link", href: "assets/file.txt", inline: [{ type: "text", text: "File" }] },
          { type: "text", text: " [Missing](nope.txt)" },
        ],
      },
    ]);
    // By reference, it is the same link.
    expect(markdown.parse("[File][f]\n\n[f]: file.txt", withAssets)).toEqual(
      markdown.parse("[File](file.txt)", withAssets),
    );
  });

  it("shows HTML and unsafe links as written", () => {
    expect(read("a <b>x</b> [y](javascript:alert(1))")).toEqual([
      { type: "paragraph", inline: [{ type: "text", text: "a <b>x</b> [y](javascript:alert(1))" }] },
    ]);
    expect(read("<script>\nalert(1)\n</script>")).toEqual([
      { type: "verbatim", inline: [{ type: "text", text: "<script>\nalert(1)\n</script>" }] },
    ]);
  });

  it("reads the documentation of the canonical format", () => {
    const examples = documented("user/syntax/canonical-format.dall", "examples").map((value) => read(value));
    expect(examples.map(types)).toEqual([
      ["paragraph", "code"],
      ["paragraph", "code"],
    ]);
    expect(examples[0]?.[1]).toMatchObject({ language: "text", text: expect.stringMatching(/^use [\s\S]*\n}$/) });
    const [grammar = ""] = documented("user/syntax/canonical-format.dall", "grammar");
    expect(JSON.stringify(read(grammar))).toContain('{"type":"code","text":"key: ```` "}');
  });
});
