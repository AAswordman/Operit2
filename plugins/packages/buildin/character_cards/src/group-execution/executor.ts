import type { ToolPkg as ToolPkgTypes } from "../../../../../types/v201/index";
import { parseChatSelection } from "../chat-bindings";
import { jsonValue } from "../domain";
import { requireId } from "../validation";
import type { GroupContinuationTurn, GroupExecutionDependencies, GroupExecutionOutcome, GroupInitialTurn, GroupSubmissionAttachment, GroupSendDisposition, GroupSubmission, GroupSelectedTurn, GroupTurnReceipt, GroupSendDecision } from "./contracts";
import { parseGroupResponsePlan } from "./planner";
import { decodeNativeGroupSendResult } from "./contracts";

/** Owns one runtime-local sequence, including its retained failure and cancellation cursor. */
interface Session {
  input: GroupSubmission;
  inputKey: string;
  inputReady: Promise<GroupSendDecision>;
  acknowledgeInput: (decision: GroupSendDecision) => void;
  selection: string | null;
  speakers: string[];
  planned: boolean;
  transportStarted: boolean;
  finalizationAttempted: boolean;
  cursor: number;
  attempt: number;
  userMessageTimestamp: number | null;
  receipts: GroupTurnReceipt[];
  disposition: GroupSendDisposition | null;
  phase: "planning" | "running" | "cancelled" | "finishing" | "completed" | "failed" | "stopped";
  cancelled: boolean;
  activeRequestKey: string | null;
  cancellation: Promise<void> | null;
  retained: Promise<GroupExecutionOutcome> | null;
}

/** Compares JSON structurally so source object property order cannot change duplicate-submit or snapshot validation. */
function canonical(value: ToolPkgTypes.JsonValue): string {
  if (value === null || typeof value !== "object") return JSON.stringify(value);
  const parts: string[] = [];
  if (Array.isArray(value)) {
    for (const item of value) parts.push(canonical(item));
    return "[" + parts.join(",") + "]";
  }
  for (const key of Object.keys(value).sort()) parts.push(JSON.stringify(key) + ":" + canonical(value[key]));
  return "{" + parts.join(",") + "}";
}

/** Copies the SDK-typed attachment and enforces its byte-size range without reinterpreting its structure. */
function attachment(value: GroupSubmissionAttachment): GroupSubmissionAttachment {
  if (!Number.isSafeInteger(value.fileSize) || value.fileSize < 0) throw new Error("Group attachment size must be a nonnegative safe integer");
  return { ...value };
}

/** Validates and owns the exact submitted input before any planner, model or persistence call begins. */
export function validateGroupSubmission(value: GroupSubmission): GroupSubmission {
  requireId(value.selection, "group selection");
  parseChatSelection(value.selection);
  requireId(value.submissionId, "group submission id"); requireId(value.chatId, "group chat id");
  const attachments: GroupSubmissionAttachment[] = [];
  for (const item of value.attachments) attachments.push(attachment(item));
  if (value.text.trim().length === 0 && attachments.length === 0) throw new Error("Group submission requires actual text or attachments");
  if (value.replyToMessageTimestamp !== null && (!Number.isSafeInteger(value.replyToMessageTimestamp) || value.replyToMessageTimestamp < 1)) {
    throw new Error("Group reply target must be a positive safe integer timestamp");
  }
  return { submissionId: value.submissionId, chatId: value.chatId, selection: value.selection, runtime: value.runtime, notifyReply: value.notifyReply, text: value.text, attachments, replyToMessageTimestamp: value.replyToMessageTimestamp };
}

/** Retains both original failures when execution and its separately requested cancellation fail. */
export class GroupExecutionFailures extends Error {
  /** Exposes both original error objects rather than rewriting or discarding either failure. */
  constructor(readonly executionFailure: unknown, readonly cancellationFailure: unknown) {
    super("Group execution and cancellation both failed"); this.name = "GroupExecutionFailures";
  }
}

/** Retains the original execution failure and the independent native sequence release failure. */
export class GroupExecutionReleaseFailures extends Error {
  /** Preserves both exact failure objects without replacing either with a manufactured completion result. */
  constructor(readonly executionFailure: unknown, readonly releaseFailure: unknown) {
    super("Group execution and native sequence release both failed"); this.name = "GroupExecutionReleaseFailures";
  }
}

/** Runs ordered plugin-owned sequences using mandatory real transports, with no SDK method invented by this controller. */
export class GroupExecutionController {
  private readonly sessions = new Map<string, Session>();
  private readonly chats = new Map<string, string>();

  /** Accepts only explicit domain and transport dependencies; it never creates a default or partially working backend. */
  constructor(private readonly dependencies: GroupExecutionDependencies) {}

  /** Starts one retained submission, replacing only a settled cancelled sequence and rejecting active competitors. */
  submit(input: GroupSubmission): Promise<GroupExecutionOutcome> {
    const saved = validateGroupSubmission(input), key = JSON.stringify([saved.chatId, saved.submissionId]), inputKey = canonical(jsonValue(saved));
    const existing = this.sessions.get(key);
    if (existing !== undefined) {
      if (existing.inputKey !== inputKey) throw new Error("Duplicate group submission id has a different input");
      if (existing.retained === null) throw new Error("Group submission retained result was not initialized");
      return existing.retained;
    }
    const previousKey = this.chats.get(saved.chatId);
    const previous = previousKey === undefined ? null : this.sessions.get(previousKey)!;
    if (previous !== null && previous.phase !== "cancelled") throw new Error("Another group sequence already owns this chat");
    let acknowledgeInput!: (decision: GroupSendDecision) => void;
    const inputReady = new Promise<GroupSendDecision>(
      /** Exposes only an actual validated native input acknowledgement. */
      resolve => { acknowledgeInput = resolve; },
    );
    const session: Session = { input: saved, inputKey, inputReady, acknowledgeInput, selection: null, speakers: [], planned: false, transportStarted: false, finalizationAttempted: false, cursor: 0, attempt: 0, userMessageTimestamp: null,
      receipts: [], disposition: null, phase: "planning", cancelled: false, activeRequestKey: null, cancellation: null, retained: null };
    if (previous !== null) previous.phase = "stopped";
    this.sessions.set(key, session); this.chats.set(saved.chatId, key);
    session.retained = Promise.resolve().then(
      /** Starts after retaining identity so two synchronous submits cannot both begin planning. */
      () => this.run(session, true, previous),
    );
    return session.retained;
  }

  /** Waits for native input admission while retaining original failures and pre-persistence cancellation. */
  waitForInput(chatId: string, submissionId: string): Promise<GroupSendDecision> {
    const session = this.session(chatId, submissionId);
    if (session.retained === null) throw new Error("Group submission has no retained execution");
    return Promise.race([session.inputReady, session.retained.then(
      /** Rejects a completed pre-persistence cancellation instead of clearing an unsaved draft. */
      () => { throw new Error("Group execution ended before input admission"); },
    )]);
  }

  /** Records cancellation and invokes only the active correlated turn's real cancellation capability. */
  cancel(chatId: string, submissionId: string): Promise<void> {
    const session = this.session(chatId, submissionId);
    if (session.phase === "completed" || session.phase === "failed" || session.phase === "finishing" || session.phase === "stopped") throw new Error("Group sequence is no longer cancellable");
    session.cancelled = true;
    if (session.cancellation !== null) return session.cancellation;
    if (session.activeRequestKey === null) return Promise.resolve();
    const requestKey = session.activeRequestKey;
    session.cancellation = Promise.resolve().then(
      /** Retains synchronous and asynchronous host cancellation failures identically without retrying the request. */
      () => this.dependencies.transport.cancel({ chatId, requestKey, runtime: session.input.runtime }),
    );
    return session.cancellation;
  }

  /** Resumes only a settled cancelled cursor without rerunning the planner or submitting the original user input twice. */
  resume(chatId: string, submissionId: string): Promise<GroupExecutionOutcome> {
    const session = this.session(chatId, submissionId);
    if (session.phase !== "cancelled" || session.activeRequestKey !== null) throw new Error("Only a settled cancelled group sequence can resume");
    session.cancelled = false; session.cancellation = null; session.phase = session.planned ? "running" : "planning";
    session.retained = Promise.resolve().then(
      /** Reuses the acknowledged cursor and calls the planner only when cancellation prevented its first invocation. */
      () => this.run(session, !session.planned),
    );
    return session.retained;
  }

  /** Stops and releases the exact retained plan before its original history can be removed. */
  async stopForHistoryTruncate(chatId: string, submissionId: string): Promise<void> {
    const session = this.session(chatId, submissionId);
    if (session.phase === "failed" || session.phase === "stopped" || session.phase === "completed") return;
    if (session.phase === "planning" || session.phase === "running") await this.cancel(chatId, submissionId);
    await session.retained;
    if (session.phase === "cancelled") {
      if (session.transportStarted) {
        await this.dependencies.transport.abandon({ submissionId, chatId, runtime: session.input.runtime });
      }
      session.phase = "stopped";
      this.chats.delete(chatId);
    }
  }

  /** Requires an exact retained session and never reconstructs one from current selection or history guesses. */
  private session(chatId: string, submissionId: string): Session {
    requireId(chatId, "group chat id"); requireId(submissionId, "group submission id");
    const session = this.sessions.get(JSON.stringify([chatId, submissionId]));
    if (session === undefined) throw new Error("Group submission does not exist in this runtime");
    return session;
  }

  /** Rechecks actual binding and member references before every turn, including a cancelled turn's resumed execution. */
  private async current(session: Session, participantId: string | null): Promise<void> {
    const selection = await this.dependencies.readSelection(session.input.chatId), parsed = parseChatSelection(selection);
    if (parsed.kind !== "group") throw new Error("Group execution requires a real group selection");
    if (session.input.selection !== selection) throw new Error("Submitted group selection differs from the actual conversation binding");
    if (session.selection === null) session.selection = selection;
    else if (session.selection !== selection) throw new Error("Chat selection changed during group execution");
    const participants = await this.dependencies.readParticipants(selection);
    if (participantId !== null) {
      let matches = 0;
      for (const participant of participants) if (participant.id === participantId) matches++;
      if (matches !== 1) throw new Error("Planned group participant was deleted or removed: " + participantId);
    }
  }

  /** Produces a progress copy from real receipts and the retained cursor, including explicit cancellation before persistence. */
  private outcome(session: Session, status: GroupExecutionOutcome["status"]): GroupExecutionOutcome {
    if (session.selection === null) throw new Error("Group outcome has no authenticated selection");
    const receipts: GroupTurnReceipt[] = [];
    for (const item of session.receipts) receipts.push({ ...item, assistant: item.assistant === null ? null : { ...item.assistant } });
    return { status, disposition: session.disposition, submissionId: session.input.submissionId, chatId: session.input.chatId, selection: session.selection,
      cursor: session.cursor, plannedTurns: session.speakers.length, userMessageTimestamp: session.userMessageTimestamp, receipts };
  }

  /** Persists original input before planning and applies each exact native result once. */
  private async send(session: Session, requested: GroupInitialTurn | GroupContinuationTurn): Promise<GroupExecutionOutcome | null> {
    session.activeRequestKey = "kind" in requested ? requested.requestKey : requested.turn.requestKey;
    session.transportStarted = true;
    const value = "kind" in requested ? await this.dependencies.transport.submit(requested) : await this.dependencies.transport.continue(requested);
    const decision = decodeNativeGroupSendResult(value, requested, session.userMessageTimestamp);
    if ("kind" in requested) session.acknowledgeInput(decision);
    session.activeRequestKey = null;
    if (session.cancellation !== null) await session.cancellation;
    if (decision.type !== "committed") {
      session.disposition = decision; session.finalizationAttempted = true;
      await this.dependencies.transport.abandon({ submissionId: session.input.submissionId, chatId: session.input.chatId, runtime: session.input.runtime });
      session.phase = "stopped"; this.chats.delete(session.input.chatId);
      return this.outcome(session, decision.type);
    }
    const accepted = decision.receipt;
    if (accepted.userMessageTimestamp !== null) session.userMessageTimestamp = accepted.userMessageTimestamp;
    session.receipts.push(accepted);
    if (accepted.status === "completed" && !("kind" in requested)) session.cursor++;
    if (accepted.status === "cancelled" || session.cancelled) {
      session.phase = "cancelled"; return this.outcome(session, "cancelled");
    }
    return null;
  }

  /** Releases a replaced cancelled sequence, records input once, and summarizes only after the final reply. */
  private async run(session: Session, plan: boolean, previous: Session | null = null): Promise<GroupExecutionOutcome> {
    try {
      if (previous !== null && previous.transportStarted) {
        previous.finalizationAttempted = true;
        await this.dependencies.transport.abandon({ submissionId: previous.input.submissionId, chatId: previous.input.chatId, runtime: previous.input.runtime });
      }
      await this.current(session, null);
      if (session.selection === null) throw new Error("Group execution selection is not initialized");
      if (session.cancelled) { session.phase = "cancelled"; return this.outcome(session, "cancelled"); }
      if (session.userMessageTimestamp === null) {
        const recorded = await this.send(session, { kind: "record_only", submission: session.input,
          requestKey: JSON.stringify([session.input.chatId, session.input.submissionId, "input", session.attempt++]) });
        if (recorded !== null) return recorded;
      }
      if (plan) {
        session.phase = "planning";
        const participants = await this.dependencies.readParticipants(session.selection);
        if (session.cancelled) { session.phase = "cancelled"; return this.outcome(session, "cancelled"); }
        const planned = await this.dependencies.plan(participants, session.input.text);
        const checked = parseGroupResponsePlan(JSON.stringify(planned), participants);
        for (const round of checked.rounds) for (const entry of round) if (entry.speak) session.speakers.push(entry.id);
        session.planned = true;
      }
      session.phase = "running";
      while (session.cursor < session.speakers.length) {
        if (session.cancelled) { session.phase = "cancelled"; return this.outcome(session, "cancelled"); }
        const participantId = session.speakers[session.cursor];
        await this.current(session, participantId);
        if (session.cancelled) { session.phase = "cancelled"; return this.outcome(session, "cancelled"); }
        if (session.userMessageTimestamp === null) throw new Error("Group reply requires its persisted original user message");
        const final = session.cursor === session.speakers.length - 1;
        const turn: GroupSelectedTurn = {
          requestKey: JSON.stringify([session.input.chatId, session.input.submissionId, session.cursor, session.attempt++]),
          selection: session.selection, participantId, notifyReply: session.input.notifyReply && final,
          summaryPolicy: final ? "after_reply" : "defer",
        };
        const stopped = await this.send(session, { submissionId: session.input.submissionId, chatId: session.input.chatId,
          runtime: session.input.runtime, userMessageTimestamp: session.userMessageTimestamp, turn });
        if (stopped !== null) return stopped;
      }
      if (session.cancelled) { session.phase = "cancelled"; return this.outcome(session, "cancelled"); }
      if (session.userMessageTimestamp === null) throw new Error("Completed group sequence has no actual persisted user message");
      session.phase = "finishing"; session.finalizationAttempted = true;
      await this.dependencies.transport.finish({ submissionId: session.input.submissionId, chatId: session.input.chatId, runtime: session.input.runtime,
        userMessageTimestamp: session.userMessageTimestamp, receipts: this.outcome(session, "completed").receipts });
      session.phase = "completed"; this.chats.delete(session.input.chatId);
      return this.outcome(session, "completed");
    } catch (error) {
      session.phase = "failed"; session.activeRequestKey = null; this.chats.delete(session.input.chatId);
      let failure = error;
      if (session.cancellation !== null) {
        try { await session.cancellation; }
        catch (cancellationError) {
          if (cancellationError !== error) failure = new GroupExecutionFailures(error, cancellationError);
        }
      }
      if (session.transportStarted && !session.finalizationAttempted) {
        session.finalizationAttempted = true;
        try { await this.dependencies.transport.abandon({ submissionId: session.input.submissionId, chatId: session.input.chatId, runtime: session.input.runtime }); }
        catch (releaseError) { throw new GroupExecutionReleaseFailures(failure, releaseError); }
      }
      throw failure;
    }
  }
}
