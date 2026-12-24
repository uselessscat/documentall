// Small, HTML-free reading of prose: the result is rendered as elements, so
// document text can never inject markup.

export type Inline =
  | { type: "text" | "code" | "strong"; text: string }
  | { type: "mention"; id: string }
  | { type: "link"; href: string };

export type Block =
  | { type: "paragraph" | "heading"; inline: Inline[] }
  | { type: "list"; ordered: boolean; items: Inline[][] }
  | { type: "code"; text: string };

const INLINE = /`([^`\n]+)`|\*\*([^*\n]+)\*\*|(https?:\/\/[^\s<>"')\]]+)|@([A-Za-z0-9_.-]+)/g;
const ITEM = /^\s*(?:[-*]|(\d+)[.)])\s+(.*)$/;

export function parseInline(text: string, isNode: (id: string) => boolean): Inline[] {
  const out: Inline[] = [];
  const pushText = (value: string) => {
    if (!value) return;
    const last = out.at(-1);
    if (last?.type === "text") last.text += value;
    else out.push({ type: "text", text: value });
  };
  let cursor = 0;
  for (const match of text.matchAll(INLINE)) {
    pushText(text.slice(cursor, match.index));
    cursor = match.index + match[0].length;
    const [whole, code, strong, url, mention] = match;
    if (code !== undefined) {
      out.push({ type: "code", text: code });
    } else if (strong !== undefined) {
      out.push({ type: "strong", text: strong });
    } else if (url !== undefined) {
      const href = url.replace(/[.,;:]+$/, "");
      out.push({ type: "link", href });
      pushText(url.slice(href.length));
    } else if (mention !== undefined) {
      // Same trimming rule as the engine: trailing punctuation is prose.
      const id = mention.replace(/[.,;:]+$/, "");
      if (id && isNode(id)) {
        out.push({ type: "mention", id });
        pushText(mention.slice(id.length));
      } else {
        pushText(whole);
      }
    }
  }
  pushText(text.slice(cursor));
  return out;
}

export function parseProse(text: string, isNode: (id: string) => boolean): Block[] {
  const blocks: Block[] = [];
  const lines = text.replace(/\r\n?/g, "\n").split("\n");
  let paragraph: string[] = [];
  const flush = () => {
    if (paragraph.length > 0) {
      blocks.push({ type: "paragraph", inline: parseInline(paragraph.join("\n"), isNode) });
    }
    paragraph = [];
  };
  for (let index = 0; index < lines.length; index += 1) {
    const line = lines[index] ?? "";
    const fence = /^\s*(`{3,}|~{3,})/.exec(line)?.[1];
    if (fence) {
      flush();
      const code: string[] = [];
      for (index += 1; index < lines.length && !lines[index]?.trim().startsWith(fence); index += 1) {
        code.push(lines[index] ?? "");
      }
      blocks.push({ type: "code", text: code.join("\n") });
      continue;
    }
    const heading = /^#{1,6}\s+(.*)$/.exec(line);
    if (heading) {
      flush();
      blocks.push({ type: "heading", inline: parseInline(heading[1] ?? "", isNode) });
      continue;
    }
    const item = ITEM.exec(line);
    if (item) {
      flush();
      const ordered = item[1] !== undefined;
      const inline = parseInline(item[2] ?? "", isNode);
      const last = blocks.at(-1);
      const continues = last?.type === "list" && last.ordered === ordered && lines[index - 1]?.trim();
      if (continues) last.items.push(inline);
      else blocks.push({ type: "list", ordered, items: [inline] });
      continue;
    }
    if (line.trim() === "") flush();
    else paragraph.push(line);
  }
  flush();
  return blocks;
}
