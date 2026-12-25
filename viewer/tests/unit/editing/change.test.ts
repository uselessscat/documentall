import { describe, expect, it } from "vitest";
import { guarded, type Op } from "../../../src/lib/editing/change";
import { readModel } from "../../../src/lib/session/model";
import { exported } from "../support/exports";
import { nodeOf } from "../support/fixtures";

describe("hashes of what was read", () => {
  const { byId, ...model } = readModel(exported("r1"));
  const node = nodeOf({ byId, ...model }, "FR-07");
  const text = { kind: "string" as const, text: "x" };
  const sent = (...ops: Op[]) => guarded(ops, byId).map((op) => ("expect_hash" in op ? op.expect_hash : undefined));

  it("minds only the texts of a node when only they change", () => {
    expect(node.local_hash).not.toBe(node.subtree_hash);
    expect(sent({ op: "set", id: "FR-07", field: "title", value: text })).toEqual([node.local_hash]);
    expect(sent({ op: "flag", id: "FR-07", flag: null })).toEqual([node.local_hash]);
  });

  it("minds what the texts leave out when that is what changes", () => {
    const reference = node.fields.find((field) => field.value_kind === "ref");
    if (!reference) throw new Error("no reference");
    const wide = [node.subtree_hash];
    expect(sent({ op: "add", id: "FR-07", field: "any", value: { kind: "ref", id: "X" } })).toEqual(wide);
    expect(sent({ op: "remove", id: "FR-07", field: reference.key })).toEqual(wide);
    expect(sent({ op: "delete", id: "FR-07" })).toEqual(wide);
  });

  it("has none for what the same batch creates", () => {
    const create: Op = { op: "create", type: "t", id: "NEW", fields: {}, parent: "FR-07" };
    expect(sent(create, { op: "add", id: "NEW", field: "title", value: text })).toEqual([undefined, undefined]);
  });
});
