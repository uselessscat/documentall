import { describe, expect, it } from "vitest";
import type { CheckAnswer, CheckDef, CheckRecord } from "../../../src/lib/model/types";
import {
  askedBy,
  checkResults,
  describeCheck,
  failingChecks,
  nodeChecks,
  typeChecks,
} from "../../../src/lib/presentation/checks";
import { bundle } from "../support/library";

const { profile } = bundle;
const OBLIGATION = "_std::docs::obligation";

describe("checks of the types", () => {
  it("tells which types ask something of another", () => {
    expect(askedBy(profile, "library::fr")).toContain(OBLIGATION);
    expect(askedBy(profile, "_std::docs::ac")).toContain("library::fr");
    // Its own checks are not somebody else's.
    expect(askedBy(profile, OBLIGATION)).toEqual([]);
  });

  it("gives a document the answers of its checks, what needs work first", () => {
    const [first] = bundle.nodes;
    const type = profile.types[OBLIGATION];
    if (!first || !type) throw new Error("no node");
    const check = (strategy: string): CheckDef => ({ kind: "test", strategy, severity: "error", origin: OBLIGATION });
    const evidence = (strategy: string) => ({ strategy, target: "a", kind: "junit", status: "failed", detail: "" });
    const doc = { ...first, id: "O", type: OBLIGATION, tests: [evidence("run"), evidence("other")] };
    const types = {
      [OBLIGATION]: { ...type, checks: { a: check("none"), b: { ...check("run"), message: "Because" } } },
    };
    const record = (name: string, status: CheckAnswer["status"]): CheckRecord => ({
      type: OBLIGATION,
      check: name,
      state: "fails",
      answers: [
        { node: "O", status },
        { node: "P", status: "met" },
      ],
    });
    const found = nodeChecks(
      { profile: { ...profile, types }, checks: [record("a", "met"), record("b", "failed")] },
      doc,
    );
    expect(found).toMatchObject([
      { name: "b", status: "failed", text: "Because", evidence: [{ strategy: "run" }] },
      { name: "a", status: "met", evidence: [] },
    ]);
  });

  it("does not count as met what nobody checked", () => {
    const [first] = typeChecks(profile).filter(({ kind }) => kind === OBLIGATION);
    if (!first) throw new Error("no check");
    const record = (state: CheckRecord["state"], ...status: CheckAnswer["status"][]): CheckRecord => ({
      type: OBLIGATION,
      check: first.name,
      state,
      answers: status.map((status, index) => ({ node: `N${index}`, status })),
    });
    const checks = [record("passes", "met"), record("unchecked", "met", "unchecked"), record("fails", "missing")];
    const [failed, unchecked] = checkResults({ checks, profile });
    expect(failed?.state).toBe("fails");
    expect(unchecked).toMatchObject({
      state: "unchecked",
      passes: [{ node: "N0" }],
      unchecked: [{ node: "N1" }],
      failures: [],
      others: [],
    });
    expect(failingChecks({ checks })).toBe(1);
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

  it("shows what the engine answered, what fails first", () => {
    const answer = (node: string, status: CheckAnswer["status"]) => ({ node, status });
    const [first] = typeChecks(profile).filter(({ kind }) => kind === OBLIGATION);
    if (!first) throw new Error("no check");
    const checks: CheckRecord[] = [
      {
        type: "library::fr",
        check: "approved_has_ac",
        state: "not_applicable",
        answers: [answer("A", "not_applicable")],
      },
      {
        type: OBLIGATION,
        check: first.name,
        state: "fails",
        answers: [answer("B", "met"), answer("C", "missing"), answer("D", "failed"), answer("E", "not_applicable")],
      },
      { type: "gone", check: "gone", state: "fails", answers: [] },
    ];
    const results = checkResults({ profile, checks });
    expect(results.map(({ state }) => state)).toEqual(["fails", "not_applicable"]);
    const ids = (list: CheckAnswer[] = []) => list.map(({ node }) => node);
    expect(ids(results[0]?.failures)).toEqual(["C", "D"]);
    expect(ids(results[0]?.passes)).toEqual(["B"]);
    expect(ids(results[0]?.others)).toEqual(["E"]);
    expect(failingChecks({ checks: checks.slice(0, 2) })).toBe(1);
    // The example, as exported: a standard type that nobody writes has no answers.
    expect(checkResults(bundle).map(({ kind }) => kind)).not.toContain("_std::docs::fr");
  });
});
