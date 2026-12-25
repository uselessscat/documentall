// What each type asks of its documents, in words.

import type { Bundle } from "../model/bundle";
import { kindLabel } from "../model/kinds";
import type { CheckDef, Evidence, Profile } from "../model/types";

export interface TypeCheck {
  kind: string;
  name: string;
  check: CheckDef;
}

/** The checks of every type, its own and the inherited ones. */
export function typeChecks(profile: Profile): TypeCheck[] {
  return Object.entries(profile.types).flatMap(([kind, type]) =>
    Object.entries(type.checks ?? {}).map(([name, check]) => ({ kind, name, check })),
  );
}

/** Checks of a type, and those of other types that its documents can answer. */
export function checksAbout(profile: Profile, kind: string): TypeCheck[] {
  return typeChecks(profile).filter(
    (item) => item.kind === kind || item.check.child === kind || item.check.from?.includes(kind),
  );
}

export function describeCheck(profile: Profile, { kind, check }: TypeCheck): string {
  const label = (name: string) => (name === "*" ? "node" : kindLabel(profile, name));
  const field = check.when_field;
  const stage = field ? ` with ${field} ${check.when_value?.join(" or ") ?? "set"}` : "";
  const through = check.field ? ` through ${check.field}` : "";
  const asked = {
    field: `must have ${check.field}`,
    child: `must contain ${label(check.child ?? "*")}`,
    incoming: `must be referenced${check.from ? ` from ${check.from.map(label).join(" or ")}` : ""}${through}`,
    test: `${check.optional ? "can" : "must"} have evidence of ${check.strategy}`,
  }[check.kind];
  return `${label(kind)}${stage} ${asked}`;
}

/** A document that makes a check fail and, for its evidence, what is wrong with it. */
export interface Failure {
  id: string;
  reason?: string;
}

export interface CheckResult {
  name: string;
  text: string;
  failures: Failure[];
}

type Answers = Pick<Bundle, "gaps" | "nodes">;

/** States of evidence that do not support its document. */
const UNSUPPORTED = new Set(["failed", "not_found", "no_result", "low_coverage"]);

/** `*` is a whole report: only its result says something. */
function describeEvidence({ target, status, detail }: Evidence): string {
  const state = `${target === "*" ? "" : `${target} `}${status.replaceAll("_", " ")}`;
  return detail ? `${state}: ${detail}` : state;
}

/** Documents without what the check asks, and those whose evidence does not support them. */
export function failuresOf({ gaps, nodes }: Answers, { kind, name, check }: TypeCheck): Failure[] {
  const missing = gaps.filter((gap) => gap.source_kind === kind && gap.check === name).map((gap) => ({ id: gap.source }));
  if (check.kind !== "test") return missing;
  const unsupported = nodes
    .filter((node) => node.kind === kind)
    .flatMap((node) => {
      const wrong = (node.tests ?? []).filter((test) => test.strategy === check.strategy && UNSUPPORTED.has(test.status));
      const reason = wrong.map(describeEvidence).join("; ");
      return reason ? [{ id: node.id, reason }] : [];
    });
  return [...missing, ...unsupported];
}

/** Every check by type, the types with something wrong first. */
export function checkResults(bundle: Answers & Pick<Bundle, "profile">): { kind: string; checks: CheckResult[] }[] {
  const byKind = new Map<string, CheckResult[]>();
  for (const item of typeChecks(bundle.profile)) {
    const text = item.check.message ?? describeCheck(bundle.profile, item);
    const result = { name: item.name, text, failures: failuresOf(bundle, item) };
    byKind.set(item.kind, [...(byKind.get(item.kind) ?? []), result]);
  }
  const fails = (checks: CheckResult[]) => Number(checks.some(({ failures }) => failures.length > 0));
  return [...byKind].map(([kind, checks]) => ({ kind, checks })).sort((a, b) => fails(b.checks) - fails(a.checks));
}

export function failingChecks(bundle: Answers & Pick<Bundle, "profile">): number {
  return typeChecks(bundle.profile).filter((item) => failuresOf(bundle, item).length > 0).length;
}
