import type { Diagnostic, Envelope, Op, WriteResult } from "./types";

/** A rejected request, carrying the engine's diagnostics when it sent any. */
export class ApiError extends Error {
  constructor(
    message: string,
    readonly status: number,
    readonly diagnostics: Diagnostic[] = [],
  ) {
    super(message);
  }
}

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

/** The model as it is on disk; `null` when it is still the one tagged `etag`. */
export async function fetchModel(
  etag: string | null,
  signal?: AbortSignal,
): Promise<{ text: string; etag: string | null } | null> {
  const response = await request("api/model", {
    headers: etag ? { "If-None-Match": etag } : {},
    ...(signal ? { signal } : {}),
  });
  if (response.status === 304) return null;
  return { text: await response.text(), etag: response.headers.get("ETag") };
}

async function write(path: string, token: string, body: unknown): Promise<Envelope<WriteResult>> {
  const response = await request(path, {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Dall-Token": token },
    body: JSON.stringify(body),
  });
  return (await response.json()) as Envelope<WriteResult>;
}

/** What the person is about to write: semantic operations or acknowledgements. */
export type Change =
  | { type: "ops"; ops: Op[] }
  | { type: "ack"; targets: { id: string; at: string }[] };

/** Validate a change over `revision`; the result can be confirmed by its `proposal_id`. */
export function previewChange(
  change: Change,
  { token, revision }: { token: string; revision: string },
): Promise<Envelope<WriteResult>> {
  const common = { expect_revision: revision, dry_run: true };
  return change.type === "ops"
    ? write("api/ops", token, { ops: change.ops, ...common })
    : write("api/ack", token, { targets: change.targets, ...common });
}

/** Write a previewed change. Repeating it returns the first result. */
export function confirmChange(proposalId: string, token: string): Promise<Envelope<WriteResult>> {
  return write(`api/changes/${encodeURIComponent(proposalId)}/confirm`, token, {});
}
