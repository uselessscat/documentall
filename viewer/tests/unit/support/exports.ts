// Other versions of the golden export, as if its files had changed.

import type { ModelNode } from "../../../src/lib/model/types";
import { readModel } from "../../../src/lib/session/model";
import { golden, nodeOf } from "./fixtures";

/** The golden export with another revision and other nodes. */
export function exported(revision: string, change: (node: ModelNode) => ModelNode = (node) => node): string {
  return golden("library")
    .trimEnd()
    .split("\n")
    .map((line) => {
      const record = JSON.parse(line) as { record: string };
      if (record.record === "manifest") return JSON.stringify({ ...record, revision });
      if (record.record !== "node") return line;
      return JSON.stringify(change(record as unknown as ModelNode));
    })
    .join("\n");
}
export const titled =
  (title: string) =>
  (node: ModelNode): ModelNode => {
    if (node.id !== "FR-07") return node;
    const value = { kind: "string" as const, value: title };
    return {
      ...node,
      title,
      fields: node.fields.map((field) => (field.field === "title" ? { ...field, value } : field)),
    };
  };

export const renamed = (text: string, from: string, to: string) => text.replaceAll(`"${from}"`, `"${to}"`);
/** Without a document and all that mentions its nodes. */
export function without(text: string, gone: string): string {
  const ids = [gone, ...nodeOf(readModel(text), gone).children];
  return text
    .split("\n")
    .filter((line) => !ids.some((id) => line.includes(`"${id}"`)))
    .join("\n");
}
