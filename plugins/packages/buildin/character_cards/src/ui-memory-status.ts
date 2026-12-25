import type { MemoryAutoSaveStatus } from "./model";
import { text, format } from "./lang.js";

/** Reports only relevant activity and explains delays in terms of the user's chat. */
export function memoryQueueDescription(queue: MemoryAutoSaveStatus | null, automatic: boolean): string {
  if (queue === null) return text("memoryStatusNoChat");
  const lines: string[] = [];
  if (queue.processingCandidates > 0) lines.push(format("memoryStatusWorking", queue.processingCandidates));
  if (queue.pendingCandidates > 0) lines.push(format("memoryStatusPending", queue.pendingCandidates, queue.pendingChats));
  if (queue.failedCandidates > 0) lines.push(format("memoryStatusFailed", queue.failedCandidates));
  if (lines.length === 0) lines.push(text("memoryStatusIdle"));
  if (!automatic) {
    lines.push(text("memoryStatusDisabled"));
  } else if (queue.pendingCandidates > 0) {
    if (queue.pendingCandidates < 5) lines.push(text("memoryStatusWaiting"));
    if (queue.nextRunAtMs === 0) lines.push(text("noNextCheckScheduled"));
    else if (queue.minutesUntilNextRun > 0) lines.push(format("nextCheckInAboutMin", queue.minutesUntilNextRun));
  }
  if (queue.lastError !== "") lines.push("\n" + queue.lastError);
  return lines.join("\n");
}
