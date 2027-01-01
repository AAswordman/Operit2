import type { MemoryAutoSaveStatus } from "./model";
import { text, format } from "./lang.js";
import { memoryHint } from "./ui-feedback";

/** Shows one current activity and only the guidance needed for the next action. */
export function memoryQueueDescription(queue: MemoryAutoSaveStatus | null, automatic: boolean): string {
  if (!queue) return text("memoryStatusNoChat");
  const lines: string[] = [];
  if (queue.processingCandidates > 0) lines.push(format("memoryStatusWorking", queue.processingCandidates));
  else if (queue.pendingCandidates > 0) lines.push(format("memoryStatusPending", queue.pendingCandidates, queue.pendingChats));

  if (queue.failedCandidates > 0) lines.push(memoryHint(queue.issue, "memoryStatusFailed"));
  if (!automatic) lines.push(text("memoryStatusDisabled"));
  else if (!queue.processingCandidates && queue.pendingCandidates > 0 && !queue.failedCandidates) {
    if (queue.pendingCandidates < 5 && !queue.retryPending) lines.push(text("memoryStatusWaiting"));
    else if (queue.minutesUntilNextRun > 0) lines.push(format("nextCheckInAboutMin", queue.minutesUntilNextRun));
  }
  return lines.length ? lines.join("\n") : text("memoryStatusIdle");
}
