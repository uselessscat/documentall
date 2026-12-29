import { readFileSync } from "node:fs";
import { parseExport, type Bundle } from "../../../src/lib/model/bundle";
import type { FieldDef, ModelNode, Relation, TypeDef } from "../../../src/lib/model/types";

/** The golden exports of the Rust suite: both sides test one contract. */
export const golden = (name: "library" | "demo") =>
  readFileSync(new URL(`../../../../tests/fixtures/export/${name}.jsonl`, import.meta.url), "utf8");

export const library = (): Bundle => parseExport(golden("library"));

/** The library export with one more prose mention in a node. */
export function withMention(id: string, field: string, target: string): Bundle {
  const text = golden("library")
    .trimEnd()
    .split("\n")
    .map((line) => {
      const record = JSON.parse(line) as {
        record?: string;
        id?: string;
        mentions?: { field: string; target: string }[];
      };
      if (record.record === "node" && record.id === id) {
        record.mentions = [...(record.mentions ?? []), { field, target }];
      }
      return JSON.stringify(record);
    })
    .join("\n");
  return parseExport(text);
}

export function nodeOf(bundle: Bundle, id: string): ModelNode {
  const node = bundle.byId.get(id);
  if (!node) throw new Error(`missing ${id}`);
  return node;
}

export function typeOf(bundle: Bundle, id: string): TypeDef {
  const type = bundle.profile.types[nodeOf(bundle, id).type];
  if (!type) throw new Error(`missing type of ${id}`);
  return type;
}

export function fieldOf(type: TypeDef, name: string): FieldDef {
  const field = type.fields[name];
  if (!field) throw new Error(`missing field ${name}`);
  return field;
}

/** 400 processes with ten chained activities plus cross references. */
export function largeExport(): string {
  const base = golden("library").split("\n");
  const template = JSON.parse(base.find((line) => line.includes('"id":"BOOK-LOAN.ACTIVITY-1"')) ?? "{}") as ModelNode;
  const relation = JSON.parse(base.find((line) => line.includes('"record":"relation"')) ?? "{}") as Relation;
  const named = (value: string) =>
    template.fields.map((field) => (field.field === "title" ? { ...field, value: { kind: "string", value } } : field));
  const lines = base.slice(0, 2);
  const activities: string[] = [];
  for (let p = 0; p < 400; p += 1) {
    const children = Array.from({ length: 10 }, (_, step) => `P-${p}.A-${step}`);
    const type = "_std::docs::process";
    lines.push(
      JSON.stringify({ ...template, id: `P-${p}`, fields: named(`Process ${p}`), type, parent: null, children }),
    );
    for (const id of children) {
      lines.push(JSON.stringify({ ...template, id, fields: named(`Step ${id}`), parent: `P-${p}`, children: [] }));
      activities.push(id);
    }
  }
  for (let index = 0; index < 4400; index += 1) {
    const from = activities[index % activities.length];
    const to = activities[(index * 7 + 1) % activities.length];
    lines.push(JSON.stringify({ ...relation, from, to, occurrence: index }));
  }
  return lines.join("\n");
}
