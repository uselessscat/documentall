import { lexer, type MarkedToken, type Token, type Tokens } from "marked";
import type { Block, FormatContext, FormatStrategy, Inline } from "./format";
import { join, linkify } from "./inline";

function readInline(tokens: readonly Token[], context: FormatContext): Inline[] {
  return join(
    (tokens as MarkedToken[]).flatMap((token): Inline[] => {
      switch (token.type) {
        case "codespan":
          return [{ type: "code", text: token.text }];
        case "strong":
        case "em":
        case "del":
          return [{ type: token.type, inline: readInline(token.tokens, context) }];
        case "link": {
          if (/^https?:\/\//i.test(token.href)) {
            return [{ type: "link", href: token.href, inline: plain(readInline(token.tokens, context)) }];
          }
          // A relative path that names a project asset points to its copy.
          const resolved = context.asset?.(token.href);
          if (resolved) {
            return [{ type: "link", href: resolved.url, inline: plain(readInline(token.tokens, context)) }];
          }
          // Other schemes and unknown paths lead nowhere from here: shown as written.
          return linkify(token.raw, context);
        }
        case "image": {
          const resolved = context.asset?.(token.href);
          return resolved?.image
            ? [{ type: "image", src: resolved.url, alt: token.text }]
            : linkify(token.raw, context);
        }
        case "br":
          return [{ type: "text", text: "\n" }];
        case "escape":
          return [{ type: "text", text: token.text }];
        case "checkbox":
          return [];
        default:
          // Text, and what is not rendered (HTML, images), as written.
          return linkify(token.raw, context);
      }
    }),
  );
}

/** The inside of a link, which cannot hold other links. */
function plain(inline: readonly Inline[]): Inline[] {
  return join(
    inline.flatMap((part): Inline[] => {
      if (part.type === "link") return plain(part.inline);
      if (part.type === "mention") return [{ type: "text", text: `@${part.id}` }];
      if (part.type === "image") return [{ type: "text", text: part.alt }];
      return "inline" in part ? [{ ...part, inline: plain(part.inline) }] : [part];
    }),
  );
}

function readBlock(token: MarkedToken, context: FormatContext): Block[] {
  switch (token.type) {
    case "space":
    case "def":
    case "checkbox":
      return [];
    case "hr":
      return [{ type: "rule" }];
    case "code":
      return [{ type: "code", language: token.lang?.trim().split(/\s+/)[0] ?? "", text: token.text }];
    case "heading":
      return [{ type: "heading", level: token.depth, inline: readInline(token.tokens, context) }];
    case "blockquote":
      return [{ type: "quote", blocks: readBlocks(token.tokens, context) }];
    case "list":
      return [
        {
          type: "list",
          ordered: token.ordered,
          start: token.start === "" ? 1 : token.start,
          items: token.items.map((item) => ({
            ...(item.task ? { checked: item.checked ?? false } : {}),
            blocks: readBlocks(item.tokens, context),
          })),
        },
      ];
    case "table": {
      const cells = (row: readonly Tokens.TableCell[]) => row.map((cell) => readInline(cell.tokens, context));
      return [{ type: "table", align: token.align, header: cells(token.header), rows: token.rows.map(cells) }];
    }
    case "paragraph":
      return [{ type: "paragraph", inline: readInline(token.tokens, context) }];
    case "text":
      return [
        {
          type: "paragraph",
          inline: token.tokens ? readInline(token.tokens, context) : linkify(token.raw, context),
        },
      ];
    default:
      return [{ type: "verbatim", inline: linkify(token.raw.replace(/\n+$/, ""), context) }];
  }
}

const readBlocks = (tokens: readonly Token[], context: FormatContext): Block[] =>
  (tokens as MarkedToken[]).flatMap((token) => readBlock(token, context));

/** GitHub-flavored Markdown, with mentions of nodes. */
export const markdown: FormatStrategy = {
  id: "markdown",
  monospace: false,
  parse: (value, context) => readBlocks(lexer(value), context),
};
