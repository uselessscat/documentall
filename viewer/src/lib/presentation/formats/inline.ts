import type { FormatContext, Inline } from "./format";

// As in the engine, an address such as me@example.com is not a mention.
const LINK = /(https?:\/\/[^\s<>"')\]]+)|(?<![A-Za-z0-9_./-])@([A-Za-z0-9_.-]+)/g;
const MARK = /`([^`\n]+)`|\*\*([^*\n]+)\*\*/g;

/** Adds a part, joining consecutive text. */
function push(out: Inline[], part: Inline): void {
  const last = out.at(-1);
  if (part.type !== "text") out.push(part);
  else if (last?.type === "text") last.text += part.text;
  else if (part.text) out.push({ ...part });
}

export function join(parts: Iterable<Inline>): Inline[] {
  const out: Inline[] = [];
  for (const part of parts) push(out, part);
  return out;
}

/** Text where only URLs and mentions of nodes mean something. */
export function linkify(text: string, context: FormatContext): Inline[] {
  const out: Inline[] = [];
  let cursor = 0;
  for (const match of text.matchAll(LINK)) {
    push(out, { type: "text", text: text.slice(cursor, match.index) });
    cursor = match.index + match[0].length;
    // Same trimming rule as the engine: trailing punctuation is prose.
    const target = (match[1] ?? match[2] ?? "").replace(/[.,;:]+$/, "");
    let used = 0;
    if (match[1] !== undefined) {
      push(out, { type: "link", href: target, inline: [{ type: "text", text: target }] });
      used = target.length;
    } else if (target && context.isNode(target)) {
      push(out, { type: "mention", id: target });
      used = target.length + 1;
    }
    push(out, { type: "text", text: match[0].slice(used) });
  }
  push(out, { type: "text", text: text.slice(cursor) });
  return out;
}

/** One-line values, which are not prose: links, `code` and **strong**, all else literal. */
export function parseInline(text: string, context: FormatContext): Inline[] {
  const parts: Inline[] = [];
  let cursor = 0;
  for (const match of text.matchAll(MARK)) {
    parts.push(...linkify(text.slice(cursor, match.index), context));
    cursor = match.index + match[0].length;
    const [, code, strong = ""] = match;
    parts.push(
      code !== undefined
        ? { type: "code", text: code }
        : { type: "strong", inline: [{ type: "text", text: strong }] },
    );
  }
  parts.push(...linkify(text.slice(cursor), context));
  return join(parts);
}
