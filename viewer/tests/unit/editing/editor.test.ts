import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Editor } from "../../../src/lib/editing/editor.svelte";
import { changeWriter } from "../../../src/lib/server/api";
import type { ModelNode } from "../../../src/lib/model/types";
import { ApiError } from "../../../src/lib/session/failure";
import { LiveSession } from "../../../src/lib/session/live.svelte";
import type { Model } from "../../../src/lib/session/model";
import { exported, renamed, titled, without } from "../support/exports";
import { nodeOf } from "../support/fixtures";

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
      new LiveSession(
        { onpublish: (model: Model) => void editor?.update(model), onread: () => (editor.unread = false) },
        async () => {
          if (!reachable) throw new ApiError("gone", 0);
          return { text, etag: null };
        },
      ),
      () => "token",
      changeWriter,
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
  const flag = () => ({
    title: "Flag",
    change: { type: "ops" as const, ops: [{ op: "flag" as const, id: "FR-07", flag: null }] },
  });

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

  it("saves at once, with the hash of what is on screen", async () => {
    const { editor, disk, model } = editing();
    await disk(exported("r1"));
    let closed = 0;
    answers = [() => envelope({ changed_files: ["a"] })];
    const build = () => ({ ...flag(), onwritten: () => (closed += 1) });
    const saved = editor.save(build);
    expect([editor.saving, editor.proposal?.writing]).toEqual([true, true]);
    // Neither twice, nor hidden behind a preview.
    await Promise.all([saved, editor.save(build), editor.propose(build)]);
    const [op] = flag().change.ops;
    expect(calls).toEqual([
      { path: "api/ops", body: { ops: [{ ...op, expect_hash: nodeOf(model(), "FR-07").hash }], dry_run: false } },
    ]);
    expect([editor.proposal, editor.saving, closed, editor.notice]).toEqual([null, false, 1, "Written: a"]);
  });

  it("saves again what the form says over the current model", async () => {
    const { editor, disk } = editing();
    await disk(exported("r1"));
    const changed = (node: ModelNode) => (node.id === "FR-07" ? { ...node, hash: "h1_now" } : node);
    answers = [
      () =>
        Response.json({ ok: false, diagnostics: [{ code: "E-HASH-CONFLICT", message: "changed" }] }, { status: 409 }),
      () => envelope({ changed_files: ["a"] }),
    ];
    await editor.save(flag);
    expect(editor.saving).toBe(false);
    expect(editor.proposal).toMatchObject({ direct: true, writing: false, failure: { status: 409 } });
    await disk(exported("r2", changed));
    await editor.retry();
    expect(calls[1]?.body).toMatchObject({ ops: [{ expect_hash: "h1_now" }], dry_run: false });
    expect(editor.proposal).toBeNull();
  });

  it("keeps the preview when another program is writing", async () => {
    const { editor, disk } = editing();
    await disk(exported("r1"));
    const busy = () =>
      Response.json({ ok: false, diagnostics: [{ code: "E-PROJECT-BUSY", message: "busy" }] }, { status: 503 });
    answers = [
      () => envelope({ proposal_id: "p1", changed_files: ["a"] }),
      busy,
      () => envelope({ changed_files: ["a"] }),
    ];
    await editor.propose(flag);
    await editor.confirm();
    expect(editor.proposal).toMatchObject({ writing: false, failure: { status: 503 } });
    await editor.confirm();
    expect(calls.slice(1).map(({ path }) => path)).toEqual(["api/changes/p1/confirm", "api/changes/p1/confirm"]);
    expect(editor.proposal).toBeNull();
  });

  it("does not confirm over a model that was not previewed", async () => {
    const { editor, disk } = editing();
    await disk(exported("r1"));
    answers = [
      () => envelope({ proposal_id: "p1", changed_files: ["a"] }),
      () => envelope({ proposal_id: "p2", changed_files: ["a"] }),
    ];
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
