import type { Diagnostic } from "../model/types";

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

export interface Failure {
  message: string;
  diagnostics: Diagnostic[];
  /** HTTP status; 0 when there was no answer. */
  status: number | null;
}

export function failureOf(error: unknown): Failure {
  if (error instanceof ApiError) {
    return { message: error.message, diagnostics: error.diagnostics, status: error.status };
  }
  return { message: error instanceof Error ? error.message : String(error), diagnostics: [], status: null };
}
