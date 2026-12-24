import { describe, expect, it } from "vitest";
import { acceptsTarget, createOps, draftOf, fieldOps, missingRequired, type Draft } from "../../src/lib/edit";
import { bank, fieldOf, nodeOf, typeOf } from "./fixtures";

const bundle = bank();
const node = nodeOf(bundle, "FR-14");
const type = typeOf(bundle, "FR-14");
const base = draftOf(node, type);
const edited = (changes: Draft): Draft => ({ ...structuredClone(base), ...changes });

describe("fieldOps", () => {
  it("produces nothing for an untouched draft", () => {
    for (const each of bundle.nodes) {
      const eachType = typeOf(bundle, each.id);
      const draft = draftOf(each, eachType);
      expect(fieldOps(each, eachType, draft, structuredClone(draft))).toEqual([]);
    }
  });

  it("sets, clears and keeps the declared value kinds", () => {
    const draft = edited({
      title: [{ value: "New", role: "" }],
      priority: [{ value: "could", role: "" }],
      verification: [],
    });
    expect(fieldOps(node, type, base, draft)).toEqual(
      expect.arrayContaining([
        { op: "set", id: "FR-14", field: "title", value: { kind: "string", text: "New" } },
        { op: "set", id: "FR-14", field: "priority", value: { kind: "bare", value: "could" } },
        expect.objectContaining({ op: "remove", id: "FR-14", field: "verification" }),
      ]),
    );
  });

  it("adds and removes single values of repeated references", () => {
    const draft = edited({ relates: [{ value: "ADR.PRIV-1", role: "constrained_by" }] });
    expect(fieldOps(node, type, base, draft)).toEqual([
      {
        op: "remove",
        id: "FR-14",
        field: "relates",
        value: { kind: "ref", id: "ADR.PRIV-2", role: "constrained_by" },
      },
      {
        op: "add",
        id: "FR-14",
        field: "relates",
        value: { kind: "ref", id: "ADR.PRIV-1", role: "constrained_by" },
      },
    ]);
  });

  it("ignores values left empty", () => {
    const relates = [...(base.relates ?? []), { value: "  ", role: "" }];
    expect(fieldOps(node, type, base, edited({ relates }))).toEqual([]);
  });
});

it("creates with one value per field and adds the rest", () => {
  const draft: Draft = {
    title: [{ value: "T", role: "" }],
    relates: [
      { value: "ADR.PRIV-1", role: "constrained_by" },
      { value: "ADR.PRIV-2", role: "constrained_by" },
    ],
  };
  const ops = createOps("bank::fr", "FR-15", type, draft, { file: "requirements/FR-15.dall" });
  expect(ops).toHaveLength(2);
  expect(ops[0]).toMatchObject({ op: "create", type: "bank::fr", id: "FR-15", file: "requirements/FR-15.dall" });
  expect(ops[1]).toMatchObject({ op: "add", id: "FR-15", field: "relates" });
  expect(missingRequired(type, draft)).toContain("statement");
});

it("offers only compatible reference targets", () => {
  const def = fieldOf(type, "relates");
  expect(acceptsTarget(def, "_std::docs::adr")).toBe(true);
  expect(acceptsTarget({ ...def, targets: ["_std::docs::adr"] }, "_std::docs::kpi")).toBe(false);
});
