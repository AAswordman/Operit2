import { text, type Label } from "./lang.js";
import type { MemoryIssue } from "./memory-jobs/failures";

/** Marks a localized hint created by the editor or a typed service result. */
export class InputError extends Error {}

/** Displays trusted field hints while keeping host and provider diagnostics out of views. */
export function uiFeedback(error: unknown, action: Label = "actionFailed"): string {
  return error instanceof InputError ? error.message : text(action);
}

/** Selects an action from the explicit job or service code. Older jobs have no code. */
export function memoryHint(issue: MemoryIssue | null | undefined, action: Label): string {
  switch (issue) {
    case "credentials": return text("memoryServiceKey");
    case "configuration":
    case "response": return text("memoryServiceSettings");
    case "unavailable": return text("memoryServiceOffline");
    case "duplicateTitle": return text("memoryTitleTaken");
    default: return text(action);
  }
}
