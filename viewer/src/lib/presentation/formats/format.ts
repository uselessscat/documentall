// What a prose format is: a strategy that reads text into blocks. Blocks are
// rendered as elements, never as HTML, so no format can inject markup.

export type Inline =
  | { type: "text" | "code"; text: string }
  | { type: "strong" | "em" | "del"; inline: Inline[] }
  | { type: "mention"; id: string }
  | { type: "link"; href: string; inline: Inline[] }
  | { type: "image"; src: string; alt: string };

export type Align = "left" | "center" | "right" | null;

export interface ListItem {
  /** State of a task; absent in ordinary items. */
  checked?: boolean;
  blocks: Block[];
}

export type Block =
  | { type: "paragraph"; inline: Inline[] }
  /** Text whose spaces and line breaks are kept. */
  | { type: "verbatim"; inline: Inline[] }
  | { type: "heading"; level: number; inline: Inline[] }
  | { type: "list"; ordered: boolean; start: number; items: ListItem[] }
  | { type: "quote"; blocks: Block[] }
  | { type: "table"; align: Align[]; header: Inline[][]; rows: Inline[][][] }
  | { type: "code"; language: string; text: string }
  | { type: "rule" };

export interface FormatContext {
  /** Whether `@id` is a link to a node. */
  isNode(id: string): boolean;
  /** URL of a relative link or image in this text, when it names a project asset. */
  asset?(target: string): { url: string; image: boolean } | undefined;
}

export interface FormatStrategy {
  /** Name that profiles write in `format:`. */
  readonly id: string;
  /** Whether it is edited in a monospaced font. */
  readonly monospace: boolean;
  parse(text: string, context: FormatContext): Block[];
}
