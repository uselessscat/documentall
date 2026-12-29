// What each type asks of its documents, in words.

import type { Bundle } from "../model/bundle";
import { accepts, kindLabel } from "../model/kinds";
import type { CheckAnswer, CheckDef, CheckRecord, Evidence, ModelNode, Profile } from "../model/types";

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

/** Types with a check that the documents of another type, `kind`, help to meet. */
export function askedBy(profile: Profile, kind: string): string[] {
  const asking = typeChecks(profile).filter(
    (item) =>
      item.kind !== kind &&
      accepts(profile, [...(item.check.from ?? []), ...(item.check.child ? [item.check.child] : [])], kind),
  );
  return [...new Set(asking.map((item) => item.kind))];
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

export type CheckState = CheckRecord["state"];

export const STATE_LABELS: Record<CheckState, string> = {
  fails: "fails",
  unchecked: "has evidence nobody checked",
  passes: "passes",
  not_applicable: "asks no document",
};

export const ANSWER_LABELS: Record<CheckAnswer["status"], string> = {
  met: "met",
  missing: "missing",
  failed: "evidence fails",
  unchecked: "evidence not checked",
  not_applicable: "does not apply yet",
};

/** What the engine answered, with the words to show it. */
export interface CheckResult {
  /** What names it in the address. */
  id: string;
  kind: string;
  name: string;
  state: CheckState;
  check: CheckDef;
  /** Why it is asked, or else the rule. */
  text: string;
  /** What it asks, in words. */
  rule: string;
  answers: CheckAnswer[];
  failures: CheckAnswer[];
  passes: CheckAnswer[];
  /** Documents whose evidence nobody checked. */
  unchecked: CheckAnswer[];
  /** Documents that it does not ask, or not yet. */
  others: CheckAnswer[];
}

const ORDER: readonly CheckState[] = ["fails", "unchecked", "passes", "not_applicable"];

/** The checks of the export: first those that fail, last those that ask nobody. */
export function checkResults({ checks, profile }: Pick<Bundle, "checks" | "profile">): CheckResult[] {
  return checks
    .flatMap(({ type: kind, check: name, state, answers }): CheckResult[] => {
      const check = profile.types[kind]?.checks?.[name];
      if (!check) return [];
      const rule = describeCheck(profile, { kind, name, check });
      const passes = answers.filter(({ status }) => status === "met");
      const unchecked = answers.filter(({ status }) => status === "unchecked");
      const others = answers.filter(({ status }) => status === "not_applicable");
      const failures = answers.filter(({ status }) => status === "missing" || status === "failed");
      return [
        {
          id: `${kind}.${name}`,
          kind,
          name,
          state,
          check,
          text: check.message ?? rule,
          rule,
          answers,
          failures,
          passes,
          unchecked,
          others,
        },
      ];
    })
    .sort((a, b) => ORDER.indexOf(a.state) - ORDER.indexOf(b.state));
}

export function failingChecks({ checks }: Pick<Bundle, "checks">): number {
  return checks.filter(({ state }) => state === "fails").length;
}

/** What a check says of one document, and the evidence that it gives. */
export interface NodeCheck {
  name: string;
  status: CheckAnswer["status"];
  text: string;
  evidence: Evidence[];
}

const URGENCY: readonly CheckAnswer["status"][] = ["failed", "missing", "unchecked", "met", "not_applicable"];

/** The answers of the engine for one document, what needs work first. */
export function nodeChecks({ checks, profile }: Pick<Bundle, "checks" | "profile">, node: ModelNode): NodeCheck[] {
  return checks
    .filter(({ type }) => type === node.type)
    .flatMap(({ type: kind, check: name, answers }): NodeCheck[] => {
      const check = profile.types[kind]?.checks?.[name];
      const answer = answers.find((item) => item.node === node.id);
      if (!check || !answer) return [];
      const evidence =
        check.kind === "test" ? (node.tests ?? []).filter(({ strategy }) => strategy === check.strategy) : [];
      return [
        { name, status: answer.status, text: check.message ?? describeCheck(profile, { kind, name, check }), evidence },
      ];
    })
    .sort((a, b) => URGENCY.indexOf(a.status) - URGENCY.indexOf(b.status));
}
