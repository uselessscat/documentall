import type { ChangeWriter, Envelope, WriteResult } from "../editing/change";
import { ApiError } from "../session/failure";
import type { ReadModel } from "../session/live.svelte";

async function request(path: string, init?: RequestInit): Promise<Response> {
  let response: Response;
  try {
    response = await fetch(path, init);
  } catch {
    throw new ApiError("The local dall server is not responding. Is `dall view` still running?", 0);
  }
  if (response.ok || response.status === 304) return response;
  const body = (await response.json().catch(() => null)) as Envelope<unknown> | null;
  const diagnostics = body?.diagnostics ?? [];
  throw new ApiError(
    diagnostics[0]?.message ?? `Request failed (${response.status})`,
    response.status,
    diagnostics,
  );
}

export async function fetchSession(): Promise<{ edit: boolean }> {
  const envelope = (await (await request("api/session")).json()) as Envelope<{ edit: boolean }>;
  return { edit: envelope.data?.edit ?? false };
}

/** The model as it is on disk. */
export const fetchModel: ReadModel = async (etag, signal) => {
  const response = await request("api/model", {
    headers: etag ? { "If-None-Match": etag } : {},
    ...(signal ? { signal } : {}),
  });
  if (response.status === 304) return null;
  return { text: await response.text(), etag: response.headers.get("ETag") };
};

async function write(path: string, token: string, body: unknown): Promise<Envelope<WriteResult>> {
  const response = await request(path, {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Dall-Token": token },
    body: JSON.stringify(body),
  });
  return (await response.json()) as Envelope<WriteResult>;
}

export const changeWriter: ChangeWriter = {
  preview(change, { token, revision }) {
    const common = { expect_revision: revision, dry_run: true };
    return change.type === "ops"
      ? write("api/ops", token, { ops: change.ops, ...common })
      : write("api/ack", token, { targets: change.targets, as_text: change.as_text, ...common });
  },
  confirm(proposalId, token) {
    return write(`api/changes/${encodeURIComponent(proposalId)}/confirm`, token, {});
  },
};
