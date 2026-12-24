import { kindLabel, shortKind } from "../model/kinds";
import type { ModelNode, Profile } from "../model/types";

/** A type as Markdown: its fields and what they accept. */
export function typeText(profile: Profile, kind: string): string {
  const fields = Object.entries(profile.types[kind]?.fields ?? {}).map(([name, field]) => {
    const accepts = [...field.values, ...field.targets.map(shortKind)].join(", ");
    const traits = [field.type, field.required ? "required" : "", field.many ? "many" : ""].filter(Boolean).join(", ");
    return `- **${name}** (${traits})${accepts ? `: ${accepts}` : ""}`;
  });
  return [`# ${kindLabel(profile, kind)}`, `\`${kind}\``, fields.join("\n")].filter(Boolean).join("\n\n") + "\n";
}

/** A node as Markdown, to paste it elsewhere. */
export function nodeText(node: ModelNode): string {
  const byKey = Map.groupBy(node.fields, (field) => field.key);
  const lines = [...byKey].filter(([key]) => key !== "title").map(([key, fields]) => {
    const values = fields.map((field) => (field.role ? `${field.value} (${field.role})` : field.value));
    const long = values.some((value) => value.includes("\n"));
    return `**${key.replaceAll("_", " ")}**${long ? "\n\n" : ": "}${values.join(long ? "\n\n" : ", ")}`;
  });
  return [`# ${node.id}${node.title ? ` ${node.title}` : ""}`, ...lines].join("\n\n") + "\n";
}
