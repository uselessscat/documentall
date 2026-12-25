import { describe, expect, it } from "vitest";
import type { CheckDef } from "../../../src/lib/model/types";
import { checkResults, checksAbout, describeCheck, failingChecks, failuresOf, typeChecks } from "../../../src/lib/presentation/checks";
import { bundle } from "../support/library";

const { profile } = bundle;
const OBLIGATION = "_std::docs::obligation";

describe("checks of the types", () => {
  it("shows a check in its type and in those that can answer it", () => {
    const names = (kind: string) => checksAbout(profile, kind).map(({ name }) => name);
    expect(names(OBLIGATION)).toContain("active_is_covered");
    expect(names("_std::docs::fr")).toEqual(expect.arrayContaining(["approved_has_ac", "active_is_covered"]));
    expect(names("_std::docs::ac")).toContain("approved_has_ac");
  });

  it("says in words what each strategy asks", () => {
    const say = (check: Partial<CheckDef>) =>
      describeCheck(profile, {
        kind: OBLIGATION,
        name: "x",
        check: { kind: "field", strategy: "field", severity: "error", origin: OBLIGATION, ...check },
      });
    expect(say({ field: "title", when_field: "status", when_value: ["active", "draft"] })).toBe(
      "Obligation with status active or draft must have title",
    );
    expect(say({ field: "title", when_field: "status" })).toBe("Obligation with status set must have title");
    expect(say({ kind: "child", child: OBLIGATION })).toBe("Obligation must contain Obligation");
    expect(say({ kind: "incoming" })).toBe("Obligation must be referenced");
    expect(say({ kind: "incoming", from: ["*"], field: "relates" })).toBe(
      "Obligation must be referenced from node through relates",
    );
    expect(say({ kind: "test", strategy: "unit" })).toBe("Obligation must have evidence of unit");
    expect(say({ kind: "test", strategy: "unit", optional: true })).toBe("Obligation can have evidence of unit");
  });

  it("finds the documents that do not meet one, not those of another type", () => {
    const item = typeChecks(profile).find(({ kind }) => kind === OBLIGATION);
    if (!item) throw new Error("no check");
    const gap = {
      check: item.name, origin: OBLIGATION, kind: "incoming" as const, severity: "error" as const, source: "O-1",
      source_kind: OBLIGATION, missing: [], field: null, scope: null, file: "o.dall", message: "",
    };
    const gaps = [gap, { ...gap, source: "O-2", source_kind: "other" }];
    expect(failuresOf({ gaps, nodes: [] }, item)).toEqual([{ id: "O-1" }]);
    const types = checkResults({ ...bundle, gaps });
    expect(types[0]?.kind).toBe(OBLIGATION);
    expect(types.slice(1).flatMap(({ checks }) => checks.flatMap(({ failures }) => failures))).toEqual([]);
    expect(failingChecks({ ...bundle, gaps })).toBe(1);
  });

  it("fails when the evidence does not support its document, also if it was not asked for", () => {
    const [first] = bundle.nodes;
    if (!first) throw new Error("no node");
    const evidence = (strategy: string, status: string) => ({ strategy, target: "a", kind: "junit", status, detail: "" });
    const node = (id: string, ...tests: ReturnType<typeof evidence>[]) => ({ ...first, id, kind: "k", tests });
    const nodes = [
      node("BAD", evidence("run", "failed"), evidence("run", "passed")),
      node("LOW", { ...evidence("run", "low_coverage"), target: "*", detail: "70%" }),
      node("GOOD", evidence("run", "passed"), evidence("other", "failed")),
    ];
    const check: CheckDef = { kind: "test", strategy: "run", optional: true, severity: "error", origin: "k" };
    expect(failuresOf({ gaps: [], nodes }, { kind: "k", name: "x", check })).toEqual([
      { id: "BAD", reason: "a failed" },
      { id: "LOW", reason: "low coverage: 70%" },
    ]);
  });
});
