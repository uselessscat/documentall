import { code } from "./code";
import { markdown } from "./markdown";
import { FormatRegistry } from "./registry";
import { text } from "./text";

/** Formats of the viewer and, as it is the same application, of the HTML export. */
export const formats = new FormatRegistry(markdown, text);
formats.register(code);
