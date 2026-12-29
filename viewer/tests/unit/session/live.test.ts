import { describe, expect, it } from "vitest";
import { ApiError } from "../../../src/lib/session/failure";
import { LiveSession } from "../../../src/lib/session/live.svelte";
import { exported } from "../support/exports";

type Answer = { text: string; etag: string | null } | null;

describe("live session", () => {
  /** A session whose reads are answered by hand. */
  function session() {
    const reads: {
      etag: string | null;
      signal: AbortSignal | undefined;
      answer: (value: Answer) => void;
      fail: (error: unknown) => void;
    }[] = [];
    const published: string[] = [];
    const live = new LiveSession(
      { onpublish: (model) => published.push(model.manifest.revision) },
      (etag, signal) => new Promise((answer, fail) => reads.push({ etag, signal, answer, fail })),
    );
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
