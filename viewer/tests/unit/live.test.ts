import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ApiError } from "../../src/lib/api";
import { Editor } from "../../src/lib/editing/editor.svelte";
import { LiveSession } from "../../src/lib/session/live.svelte";
import { readModel, renames, type Model } from "../../src/lib/session/model";
import type { ModelNode } from "../../src/lib/types";
import { golden, nodeOf } from "./fixtures";

type Answer = { text: string; etag: string | null } | null;

/** The golden export with another revision and other nodes. */
function exported(revision: string, change: (node: ModelNode) => ModelNode = (node) => node): string {
  return golden("library")
    .trimEnd()
    .split("\n")
    .map((line) => {
      const record = JSON.parse(line) as { record: string };
      if (record.record === "manifest") return JSON.stringify({ ...record, revision });
      if (record.record !== "node") return line;
      return JSON.stringify(change(record as unknown as ModelNode));
    })
    .join("\n");
}
const titled = (title: string) => (node: ModelNode) =>
  node.id === "FR-07"
    ? { ...node, title, fields: node.fields.map((field) => (field.key === "title" ? { ...field, value: title } : field)) }
    : node;

const renamed = (text: string, from: string, to: string) => text.replaceAll(`"${from}"`, `"${to}"`);
/** Without a document and all that mentions its nodes. */
function without(text: string, gone: string): string {
  const ids = [gone, ...nodeOf(readModel(text), gone).children];
  return text.split("\n").filter((line) => !ids.some((id) => line.includes(`"${id}"`))).join("\n");
}

describe("live session", () => {
  /** A session whose reads are answered by hand. */
  function session() {
    const reads: { etag: string | null; signal: AbortSignal | undefined; answer: (value: Answer) => void; fail: (error: unknown) => void }[] = [];
    const published: string[] = [];
    const live = new LiveSession({ onpublish: (model) => published.push(model.manifest.revision) }, (etag, signal) =>
      new Promise((answer, fail) => reads.push({ etag, signal, answer, fail })));
    return { live, reads, published };
  }

  it("keeps the same model when nothing changed", async () => {
    const { live, reads, published } = session();
    const first = live.refresh();
    expect(live.refresh()).toBe(first);
    expect(reads).toHaveLength(1);
    reads[0]?.answer({ text: exported("r1"), etag: '"1"' });
    await first;
    const { model } = live;
    const second = live.refresh();
    expect(reads[1]?.etag).toBe('"1"');
    reads[1]?.answer(null);
    await second;
    expect(live.model).toBe(model);
    expect(published).toEqual(["r1"]);
  });

  it("drops answers to reads that no longer matter", async () => {
    const { live, reads, published } = session();
    const old = live.refresh();
    const wanted = live.reload();
    expect(reads[0]?.signal?.aborted).toBe(true);
    reads[1]?.answer({ text: exported("new"), etag: '"2"' });
    await wanted;
    reads[0]?.answer({ text: exported("old"), etag: '"1"' });
    await old;
    expect(published).toEqual(["new"]);

    const pending = live.refresh();
    live.open(exported("file"));
    reads[2]?.answer({ text: exported("late"), etag: '"3"' });
    await pending;
    expect(live.model?.manifest.revision).toBe("file");
  });

  it("never reads the server again once a static export is open", async () => {
    const { live, reads, published } = session();
    live.open(exported("file"));
    // What was already under way when it was opened ends like this.
    await Promise.all([live.start(), live.reload(), live.refresh()]);
    expect(reads).toHaveLength(0);
    expect(published).toEqual(["file"]);
    expect(live.loading).toBe(false);
  });

  it("keeps the last valid model during a failure and recovers", async () => {
    const { live, reads } = session();
    const first = live.refresh();
    reads[0]?.answer({ text: exported("r1"), etag: '"1"' });
    await first;
    const { model } = live;
    const second = live.refresh();
    reads[1]?.fail(new ApiError("broken", 422));
    await second;
    expect(live.model).toBe(model);
    expect(live.failure).toMatchObject({ message: "broken", status: 422 });
    // The file is restored as it was.
    const third = live.refresh();
    reads[2]?.answer(null);
    await third;
    expect(live.failure).toBeNull();
  });
});

it("tells renamed nodes by their nid", () => {
  const before = readModel(exported("a"));
  const after = readModel(renamed(exported("b"), "OBL-07", "OBL-08"));
  expect([...renames(before, after)]).toEqual([["OBL-07", "OBL-08"]]);
  expect(renames(before, before).size).toBe(0);
});

describe("editor", () => {
  const envelope = (data: object) => Response.json({ ok: true, version: "0.1", revision: null, diagnostics: [], data });
  const calls: { path: string; body: Record<string, unknown> }[] = [];
  let answers: (() => Response)[] = [];
  beforeEach(() => {
    calls.length = 0;
    vi.stubGlobal("fetch", async (path: string, init: RequestInit) => {
      calls.push({ path, body: JSON.parse(String(init.body)) as Record<string, unknown> });
      const answer = answers.shift();
      if (!answer) throw new TypeError("no connection");
      return answer();
    });
  });
  afterEach(() => vi.unstubAllGlobals());

  function editing() {
    let text = exported("r1");
    let reachable = true;
    const editor: Editor = new Editor(
      new LiveSession({ onpublish: (model: Model) => void editor?.update(model), onread: () => (editor.unread = false) }, async () => {
        if (!reachable) throw new ApiError("gone", 0);
        return { text, etag: null };
      }),
      () => "token",
    );
    const { live } = editor as unknown as { live: LiveSession };
    const disk = async (next: string) => {
      text = next;
      await live.refresh();
    };
    const model = () => {
      if (!live.model) throw new Error("no model");
      return live.model;
    };
    return { editor, live, disk, model, disconnect: () => (reachable = false), connect: () => (reachable = true) };
  }
  const flag = () => ({ title: "Flag", change: { type: "ops" as const, ops: [{ op: "flag" as const, id: "FR-07", flag: null }] } });

  it("confirms the proposal it previewed, once", async () => {
    const { editor, disk } = editing();
    await disk(exported("r1"));
    answers = [() => envelope({ proposal_id: "p1", changed_files: ["a"] }), () => envelope({ changed_files: ["a"] })];
    await editor.propose(flag);
    expect(calls[0]).toMatchObject({ path: "api/ops", body: { expect_revision: "r1", dry_run: true } });
    await Promise.all([editor.confirm(), editor.confirm()]);
    expect(calls.slice(1)).toEqual([{ path: "api/changes/p1/confirm", body: {} }]);
    expect(editor.proposal).toBeNull();
    expect(editor.notice).toBe("Written: a");
  });

  it("does not confirm over a model that was not previewed", async () => {
    const { editor, disk } = editing();
    await disk(exported("r1"));
    answers = [() => envelope({ proposal_id: "p1", changed_files: ["a"] }), () => envelope({ proposal_id: "p2", changed_files: ["a"] })];
    await editor.propose(flag);
    await disk(exported("r2"));
    expect(editor.outdated).toBe(true);
    await editor.confirm();
    expect(calls).toHaveLength(1);
    await editor.retry();
    expect(calls[1]?.body).toMatchObject({ expect_revision: "r2" });
    expect(editor.outdated).toBe(false);
  });

  it("repeats a confirmation without an answer, and only the reading once written", async () => {
    const { editor, live, disk, disconnect, connect } = editing();
    await disk(exported("r1"));
    answers = [() => envelope({ proposal_id: "p1", changed_files: ["a"] })];
    await editor.propose(flag);
    await editor.confirm();
    expect(editor.proposal).toMatchObject({ writing: false, failure: { status: 0 } });
    expect(editor.proposal?.preview).not.toBeNull();
    disconnect();
    answers = [() => envelope({ changed_files: ["a"] })];
    await editor.confirm();
    expect(calls.at(-1)?.path).toBe("api/changes/p1/confirm");
    expect([editor.proposal, editor.unread]).toEqual([null, true]);
    const sent = calls.length;
    connect();
    await live.reload();
    expect([live.failure, editor.unread, calls.length]).toEqual([null, false, sent]);
  });

  it.each([
    ["written", () => envelope({ changed_files: ["a"] })],
    ["rejected", () => Response.json({ ok: false, diagnostics: [] }, { status: 422 })],
  ])("leaves a static export alone when a confirmation ends %s after opening it", async (_name, answer) => {
    const { editor, live, disk } = editing();
    await disk(exported("r1"));
    answers = [() => envelope({ proposal_id: "p1", changed_files: ["a"] })];
    await editor.propose(() => ({ ...flag(), next: "#/n/FR-07" }));
    let respond = (_response: Response) => {};
    vi.stubGlobal("fetch", () => new Promise<Response>((resolve) => (respond = resolve)));
    vi.stubGlobal("location", { hash: "#/view/table" });
    const confirmed = editor.confirm();
    editor.reset();
    live.open(exported("file"));
    respond(answer());
    await confirmed;
    expect(live.model?.manifest.revision).toBe("file");
    expect([editor.proposal, editor.unread, location.hash]).toEqual([null, false, "#/view/table"]);
  });

  it("does not give a draft to another node that took the ID", async () => {
    const { editor, disk, model } = editing();
    await disk(exported("r1"));
    const { nid } = nodeOf(model(), "FR-07");
    editor.toggle(model(), nodeOf(model(), "FR-07"), "edit");
    const [form] = editor.forms;
    if (!form) throw new Error("no form");
    form.draft.title = [{ value: "Mine", role: "" }];

    await disk(renamed(exported("r2"), nid, "n_another"));
    expect(nodeOf(model(), "FR-07").nid).toBe("n_another");
    expect([form.lost, form.node.nid]).toEqual([true, nid]);
    expect(form.draft.title).toEqual([{ value: "Mine", role: "" }]);
    expect(editor.formOf(nodeOf(model(), "FR-07"))).toBeUndefined();

    await disk(exported("r3"));
    expect(form.lost).toBe(false);
  });

  it("keeps drafts of nodes that were renamed or deleted", async () => {
    const { editor, disk, model } = editing();
    await disk(exported("r1"));
    editor.toggle(model(), nodeOf(model(), "FR-07"), "edit");
    editor.toggle(model(), nodeOf(model(), "AC-LOAN-1"), "edit");
    const [form, untouched] = editor.forms;
    if (!form || !untouched) throw new Error("no form");
    form.draft.title = [{ value: "Mine", role: "" }];

    await disk(renamed(exported("r2"), "FR-07", "FR-08"));
    expect(form.node.id).toBe("FR-08");
    expect(editor.formOf(nodeOf(model(), "FR-08"))).toBe(form);

    await disk(without(exported("r3"), "FR-07"));
    expect(editor.forms).toEqual([form]);
    expect(form.lost).toBe(true);
    expect(form.draft.title).toEqual([{ value: "Mine", role: "" }]);

    await disk(exported("r4", titled("Theirs")));
    expect([form.lost, form.node.id]).toEqual([false, "FR-07"]);
    expect(form.conflicts).toEqual({ title: [{ value: "Theirs", role: "" }] });
    form.resolve("title", "mine");
    expect(form.undecided).toBe(false);
    expect(form.draft.title).toEqual([{ value: "Mine", role: "" }]);
    expect(form.base.title).toEqual([{ value: "Theirs", role: "" }]);
  });
});
