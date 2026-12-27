import type { Bundle } from "./bundle";
import type { Profile } from "./types";

export function shortKind(kind: string): string {
  return kind.split("::").at(-1) ?? kind;
}

/** The end of `kind` that tells it apart from the rest of `kinds`: `fr`, or `user::cli` when there is another `cli`. */
export function uniqueKind(kinds: readonly string[], kind: string): string {
  const parts = kind.split("::");
  for (let from = parts.length - 1; from > 0; from -= 1) {
    const name = parts.slice(from).join("::");
    if (!kinds.some((other) => other !== kind && `::${other}`.endsWith(`::${name}`))) return name;
  }
  return kind;
}

/** Look for an explicit label along a single-component chain; otherwise use the original type's short name. */
export function kindLabel(profile: Profile, kind: string): string {
  let type = profile.types[kind];
  while (type) {
    if (type.label) return type.label;
    const [only] = type.components;
    type = only && type.components.length === 1 ? profile.types[only] : undefined;
  }
  return shortKind(kind);
}

/** `kind` and every type it is composed from, at any depth. */
export function basesOf(profile: Profile, kind: string): string[] {
  const components = profile.types[kind]?.components ?? [];
  return [...new Set([kind, ...components.flatMap((component) => basesOf(profile, component))])];
}

/** True when `kind` is `base` or is composed from it. */
export function isA(profile: Profile, kind: string, base: string): boolean {
  if (kind === base) return true;
  return (profile.types[kind]?.components ?? []).some((component) => isA(profile, component, base));
}

/** Whether `kind` is valid where the profile asks for one of `wanted`. */
export function accepts(profile: Profile, wanted: string[], kind: string): boolean {
  return wanted.some((base) => base === "*" || isA(profile, kind, base));
}

/** Kinds that have at least one node, sorted by canonical name. */
export function presentKinds(bundle: Bundle): string[] {
  return [...new Set(bundle.nodes.map((node) => node.type))].sort();
}
