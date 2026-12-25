import type { Bundle } from "./bundle";
import type { Profile } from "./types";

export function shortKind(kind: string): string {
  return kind.split("::").at(-1) ?? kind;
}

/** Own label, else the one of the type it is composed from, else its short name. */
export function kindLabel(profile: Profile, kind: string): string {
  const type = profile.types[kind];
  if (type?.label) return type.label;
  const [only, ...others] = type?.components ?? [];
  return only && others.length === 0 ? kindLabel(profile, only) : shortKind(kind);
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
  return [...new Set(bundle.nodes.map((node) => node.kind))].sort();
}
