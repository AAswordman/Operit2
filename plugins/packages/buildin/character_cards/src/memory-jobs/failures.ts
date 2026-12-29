/** A model-authored operation could not resolve its referenced records. */
export class MemoryReferenceError extends Error {}

/** The editor can ask for a different title and extraction can skip the conflicting item. */
export class MemoryTitleConflict extends MemoryReferenceError {}

/** Classifies provider failures without persisting response bodies or credentials. */
export class EmbeddingError extends Error {
  /** Preserves the HTTP status for diagnostics independently of the failure category. */
  constructor(readonly reason: "credentials" | "configuration" | "unavailable" | "response", readonly status?: number) {
    super(status === undefined ? `Embedding service ${reason}` : `Embedding request failed: HTTP ${status}`);
  }
}

/** A temporary lookup outage before extraction is safe to retry on the next pass. */
export class LookupUnavailable extends EmbeddingError {
  /** Carries the original HTTP status through the extraction boundary. */
  constructor(error: EmbeddingError) { super("unavailable", error.status); }
}

export type MemoryIssue = EmbeddingError["reason"] | "duplicateTitle";
export interface MemoryFailure { memoryIssue: MemoryIssue }

/** Exposes only explicit, actionable domain errors across IPC and job checkpoints. */
export function memoryIssue(error: unknown): MemoryIssue | null {
  if (error instanceof EmbeddingError) return error.reason;
  if (error instanceof MemoryTitleConflict) return "duplicateTitle";
  return null;
}

/** Uses HTTP status codes to distinguish authentication, temporary outages and invalid requests. */
export function embeddingFailure(status: number): EmbeddingError["reason"] {
  if (status === 401 || status === 403) return "credentials";
  if (status === 408 || status === 429 || status >= 500) return "unavailable";
  return "configuration";
}
