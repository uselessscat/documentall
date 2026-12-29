import { describe, expect, it } from "vitest";
import {
  acceptsTarget,
  createOp,
  draftOf,
  fieldOps,
  missingRequired,
  reconcile,
  type Draft,
} from "../../../src/lib/editing/draft";
import { fieldOf, library, nodeOf, typeOf } from "../support/fixtures";

const bundle = library();
const node = nodeOf(bundle, "FR-07");
const type = typeOf(bundle, "FR-07");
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
        { op: "set", id: "FR-07", field: "title", value: { kind: "string", value: "New" } },
        { op: "set", id: "FR-07", field: "priority", value: { kind: "bare", value: "could" } },
        expect.objectContaining({ op: "remove", id: "FR-07", field: "verification" }),
      ]),
    );
  });

  it("adds and removes single values of repeated references", () => {
    const draft = edited({ relates: [{ value: "ADR-CARD-1", role: "constrained_by" }] });
    expect(fieldOps(node, type, base, draft)).toEqual([
      {
        op: "remove",
        id: "FR-07",
        field: "relates",
        value: { kind: "ref", id: "ADR-CARD-2", role: "constrained_by" },
      },
      {
        op: "add",
        id: "FR-07",
        field: "relates",
        value: { kind: "ref", id: "ADR-CARD-1", role: "constrained_by" },
      },
    ]);
  });

  it("ignores values left empty", () => {
    const relates = [...(base.relates ?? []), { value: "  ", role: "" }];
    expect(fieldOps(node, type, base, edited({ relates }))).toEqual([]);
  });
});

it("creates with all the values of each field", () => {
  const draft: Draft = {
    title: [{ value: "T", role: "" }],
    relates: [
      { value: "ADR-CARD-1", role: "constrained_by" },
      { value: "ADR-CARD-2", role: "constrained_by" },
    ],
  };
  const op = createOp("library::fr", "FR-08", type, draft, { file: "requirements/FR-08.dall" });
  expect(op).toMatchObject({ op: "create", type: "library::fr", id: "FR-08", file: "requirements/FR-08.dall" });
  expect(op).toMatchObject({
    fields: {
      title: [{ kind: "string", value: "T" }],
      relates: [
        { kind: "ref", id: "ADR-CARD-1", role: "constrained_by" },
        { kind: "ref", id: "ADR-CARD-2", role: "constrained_by" },
      ],
    },
  });
  expect(missingRequired(type, draft)).toContain("statement");
});

it("offers only compatible reference targets", () => {
  const def = fieldOf(type, "relates");
  expect(acceptsTarget(bundle.profile, def, "_std::docs::adr")).toBe(true);
  expect(acceptsTarget(bundle.profile, { ...def, targets: ["_std::docs::adr"] }, "_std::docs::kpi")).toBe(false);
  expect(acceptsTarget(bundle.profile, { ...def, targets: ["_std::docs::fr"] }, "library::fr")).toBe(true);
  expect(acceptsTarget(bundle.profile, { ...def, targets: ["library::fr"] }, "_std::docs::fr")).toBe(false);
});

describe("reconcile", () => {
  const one = (value: string) => [{ value, role: "" }];
  const start: Draft = { title: one("Old"), owner: one("ana"), relates: [...one("A"), ...one("B")] };

  it("follows the disk where nothing was typed and keeps what was", () => {
    const draft = { ...start, title: one("Mine") };
    const result = reconcile(start, draft, { ...start, owner: one("eva") });
    expect(result.updated).toEqual({ owner: one("eva") });
    expect(result.conflicts).toEqual({});
    expect(result.base).toEqual({ ...start, owner: one("eva") });
  });

  it("takes the same change on both sides as done", () => {
    const both = { ...start, title: one("New") };
    expect(reconcile(start, both, both)).toEqual({ base: both, updated: {}, conflicts: {} });
  });

  it("asks when both changed, and keeps asking against the original", () => {
    const draft = { ...start, title: one("Mine") };
    const first = reconcile(start, draft, { ...start, title: one("Theirs") });
    expect(first.conflicts).toEqual({ title: one("Theirs") });
    expect(first.base.title).toEqual(one("Old"));
    const second = reconcile(first.base, draft, { ...start, title: one("Again") });
    expect(second.conflicts).toEqual({ title: one("Again") });
    // Undone on disk: only mine is left.
    expect(reconcile(first.base, draft, start).conflicts).toEqual({});
  });

  it("treats a repeated field as one unit, whatever its order", () => {
    const draft = { ...start, relates: [...one("A"), ...one("B"), ...one("C")] };
    const reordered = { ...start, relates: [...one("B"), ...one("A")] };
    expect(reconcile(start, draft, reordered).conflicts).toEqual({});
    const removed = { ...start, relates: one("A") };
    expect(reconcile(start, draft, removed).conflicts).toEqual({ relates: one("A") });
    expect(reconcile(start, draft, { ...start, relates: [] }).conflicts).toEqual({ relates: [] });
  });

  it("follows the order on disk of a repeated field nobody touched", () => {
    const relates = [...one("B"), ...one("A")];
    const result = reconcile(start, start, { ...start, relates });
    expect(result).toEqual({ base: { ...start, relates }, updated: { relates }, conflicts: {} });
  });

  it("does not take away an empty row that was just added", () => {
    const draft = { ...start, note: one("") };
    expect(reconcile(start, draft, start).updated).toEqual({});
  });
});
