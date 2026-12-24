import type { FormatStrategy } from "./format";
import { linkify } from "./inline";

/** Text as written: no marks, only links and mentions. */
export const text: FormatStrategy = {
  id: "text",
  monospace: false,
  parse: (value, context) => [{ type: "verbatim", inline: linkify(value.replace(/\n+$/, ""), context) }],
};
