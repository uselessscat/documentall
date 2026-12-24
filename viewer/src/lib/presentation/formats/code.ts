import type { FormatStrategy } from "./format";

/** The whole value is one block of code. */
export const code: FormatStrategy = {
  id: "code",
  monospace: true,
  parse: (value) => [{ type: "code", language: "", text: value.replace(/\n+$/, "") }],
};
