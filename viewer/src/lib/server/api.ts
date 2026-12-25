import type { Change, ChangeWriter, Envelope, WriteResult } from "../editing/change";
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

async function post(path: string, token: string, body: unknown): Promise<Envelope<WriteResult>> {
  const response = await request(path, {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Dall-Token": token },
    body: JSON.stringify(body),
  });
  return (await response.json()) as Envelope<WriteResult>;
}

function send({ type, ...change }: Change, token: string, how: object): Promise<Envelope<WriteResult>> {
  return post(`api/${type}`, token, { ...change, ...how });
}

export const changeWriter: ChangeWriter = {
  write(change, token) {
    return send(change, token, { dry_run: false });
  },
  preview(change, { token, revision }) {
    return send(change, token, { expect_revision: revision, dry_run: true });
  },
  confirm(proposalId, token) {
    return post(`api/changes/${encodeURIComponent(proposalId)}/confirm`, token, {});
  },
};
