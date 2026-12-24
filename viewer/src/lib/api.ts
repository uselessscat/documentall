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

  get conflict(): boolean {
    return this.status === 409;
  }
}

async function request(path: string, init?: RequestInit): Promise<Response> {
  let response: Response;
  try {
    response = await fetch(path, init);
  } catch {
    throw new ApiError("The local dall server is not responding. Is `dall view` still running?", 0);
  }
  if (response.ok) return response;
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

export async function fetchExport(): Promise<string> {
  return (await request("api/export")).text();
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

export function submit(
  change: Change,
  options: { token: string; revision: string; dryRun: boolean },
): Promise<Envelope<WriteResult>> {
  const common = { expect_revision: options.revision, dry_run: options.dryRun };
  return change.type === "ops"
    ? write("api/ops", options.token, { ops: change.ops, ...common })
    : write("api/ack", options.token, { targets: change.targets, ...common });
}
