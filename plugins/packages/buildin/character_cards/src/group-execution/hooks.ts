import { CharacterTrace, traceCharacterWork, logCharacterStatus, logCharacterFailure } from "../diagnostics";
import type { ToolPkg as ToolPkgTypes } from "../../../../../types/v201/index";
import { findChatBinding } from "../chat-storage";
import { parseChatSelection } from "../chat-bindings";
import { jsonValue } from "../domain";
import { getService } from "../service-runtime";
import { assertObject, requireId } from "../validation";
import type { GroupExecutionOutcome, GroupSubmission } from "./contracts";
import { createGroupExecutionController } from "./domain-adapter";
import { GroupExecutionController } from "./executor";
import { NativeGroupTurnTransport } from "./native-transport";

/** Retains one exact admitted submission and its genuine asynchronous outcome for each conversation. */
interface InputExecution {
  input: GroupSubmission;
  status: "running" | "settled" | "failed";
  outcome: GroupExecutionOutcome | null;
  failure: unknown;
}

let controller: GroupExecutionController | null = null;
let submissionSequence = 0;
const executions = new Map<string, InputExecution>();

/** Maps the SDK-typed submit payload while enforcing only its nullable fields and attachment consistency. */
function submission(payload: ToolPkgTypes.ChatInputEventPayload, chatId: string, selection: string): GroupSubmission {
  const { runtime, text, attachments } = payload;
  if (runtime === null) throw new Error("Group input requires an actual send-capable runtime slot");
  if (text === undefined) throw new Error("Group input requires the submitted text field");
  if (attachments === null) throw new Error("Group input requires complete native attachments");
  if (payload.attachmentCount !== attachments.length || payload.hasAttachments !== (attachments.length !== 0)) {
    throw new Error("Group input attachment counts differ from the complete native input");
  }
  return {
    submissionId: "group-input-" + (++submissionSequence), chatId, selection,
    runtime, notifyReply: payload.notifyReply, text, attachments,
    replyToMessageTimestamp: payload.replyToMessageTimestamp,
  };
}

/** Records actual settlement or the original failure without retrying or manufacturing a successful receipt. */
function observe(execution: InputExecution, work: Promise<GroupExecutionOutcome>): void {
  void work.then(
    /** Publishes only the controller's validated result and precise native message locators. */
    outcome => { execution.status = "settled"; execution.outcome = outcome;
      logCharacterStatus("群聊结束（" + outcome.status + "）", { chatId: execution.input.chatId,
        submissionId: execution.input.submissionId }); },
    /** Retains the original rejected error and exposes the background failure through the plugin log. */
    failure => { execution.status = "failed"; execution.failure = failure; logCharacterFailure("群聊失败", { chatId: execution.input.chatId, submissionId: execution.input.submissionId }, failure); },
  );
}

/** Consumes input only after native persistence, leaving planning and generation outside the submit hook. */
export async function onGroupInputSubmit(event: ToolPkgTypes.ChatInputHookEvent): Promise<ToolPkgTypes.ChatInputHookObjectResult | null> {
  if (event.eventName !== "submit_requested") return null;
  const payload = event.eventPayload;
  // Native plugin sends already carry an explicit turn; this hook never recursively replans those sends.
  if (payload.source === "Sequence") return null;
  const chatId = requireId(payload.chatId, "submitted chatId");
  return traceCharacterWork("group.input.submit", { chatId, source: payload.source ?? null,
    runtime: payload.runtime, textLength: payload.text?.length ?? 0, attachmentCount: payload.attachmentCount ?? null }, async trace => {
    const binding = await trace.step("binding.read", () => findChatBinding(chatId));
    // An unassociated chat is outside this plugin's ownership, not an unsuccessful group lookup.
    if (binding === null) { trace.event("allow", { reason: "unassociated" }); return null; }
    trace.event("binding.resolved", { selection: binding.selection });
    if (parseChatSelection(binding.selection).kind !== "group") { trace.event("allow", { reason: "not_group" }); return null; }
    const service = await trace.step("service.ready", getService);
    const input = submission(payload, chatId, binding.selection);
    trace.event("submission.created", { submissionId: input.submissionId, selection: input.selection });
    const current = executions.get(chatId);
    if (current !== undefined && current.status === "running") {
      trace.event("block", { reason: "existing_submission", submissionId: current.input.submissionId, status: current.status });
      return { action: "Block", clearInput: false, message: "上一轮群聊仍在执行，请等待结束或先停止生成", metadata: { submissionId: current.input.submissionId } };
    }
    if (controller === null) controller = createGroupExecutionController(service, new NativeGroupTurnTransport());
    const work = controller.submit(input);
    const execution: InputExecution = { input, status: "running", outcome: null, failure: null };
    executions.set(chatId, execution);
    observe(execution, work);
    trace.event("input.admission.wait", { submissionId: input.submissionId });
    const admitted = await trace.step("input.admission", () => controller!.waitForInput(chatId, input.submissionId));
    trace.event("input.admission.result", { submissionId: input.submissionId, type: admitted.type });
    if (admitted.type === "consumed") return { action: "Consume", clearInput: true, metadata: admitted.metadata };
    if (admitted.type === "blocked") return { action: "Block", clearInput: false,
      message: admitted.message === null ? undefined : admitted.message };
    if (admitted.type !== "committed" || admitted.receipt.userMessageTimestamp === null) {
      return { action: "Block", clearInput: false, message: "Group input was not persisted" };
    }
    return { action: "Consume", clearInput: true, metadata: { submissionId: input.submissionId, chatId, selection: input.selection, runtime: input.runtime } };
  });
}

/** Defines exact-submission controls and a separate read-only discovery operation. */
export type GroupExecutionRequest = { chatId: string; action: "current" } | { chatId: string; submissionId: string; action: "status" | "cancel" | "resume" };
/** Exposes only the actual retained submission's progress and failure at the package boundary. */
export interface GroupExecutionStatus {
  submissionId: string; chatId: string; status: "running" | "settled" | "failed";
  outcome: GroupExecutionOutcome | null; error: string | null;
}

/** Decodes the raw package IPC envelope once before entering the typed execution-control chain. */
function decodeGroupExecutionRequest(payload: unknown): GroupExecutionRequest {
  assertObject(payload, "group execution request");
  const chatId = requireId(payload.chatId, "group execution chatId");
  const action = payload.action;
  const keys = Object.keys(payload);
  const expected = action === "current" ? ["chatId", "action"] : ["chatId", "submissionId", "action"];
  if (keys.length !== expected.length || keys.some(key => expected.indexOf(key) < 0)) throw new Error("Group execution request has unexpected or missing fields");
  if (action === "current") return { chatId, action };
  const submissionId = requireId(payload.submissionId, "group execution submissionId");
  if (action !== "status" && action !== "cancel" && action !== "resume") throw new Error("Unknown group execution action");
  return { chatId, submissionId, action };
}

/** Requires the exact typed submission identity instead of acting on the newest execution implicitly. */
function retained(payload: Exclude<GroupExecutionRequest, { action: "current" }>): { execution: InputExecution; action: GroupExecutionRequest["action"]; controller: GroupExecutionController } {
  const execution = executions.get(payload.chatId);
  if (execution === undefined || execution.input.submissionId !== payload.submissionId || controller === null) throw new Error("Group execution has no matching retained submission");
  return { execution, action: payload.action, controller };
}

/** Reports real progress and supports precise cancellation or explicit resumption through package-local IPC. */
async function groupExecutionRequest(payload: GroupExecutionRequest): Promise<ToolPkgTypes.JsonValue> {
  if (payload.action === "current") {
    const execution = executions.get(payload.chatId);
    return execution === undefined ? null : jsonValue(executionStatus(execution));
  }
  const target = retained(payload), execution = target.execution;
  if (target.action === "cancel") {
    if (execution.status !== "running") throw new Error("Only a running group submission can be cancelled");
    await traceCharacterWork("group.cancel", { chatId: execution.input.chatId, submissionId: execution.input.submissionId },
      trace => trace.step("controller.cancel", () => target.controller.cancel(execution.input.chatId, execution.input.submissionId)));
  } else if (target.action === "resume") {
    if (execution.status !== "settled" || execution.outcome === null || execution.outcome.status !== "cancelled") throw new Error("Only a settled cancelled group submission can resume");
    const trace = new CharacterTrace("group.resume", { chatId: execution.input.chatId, submissionId: execution.input.submissionId });
    const work = target.controller.resume(execution.input.chatId, execution.input.submissionId);
    trace.event("accepted");
    execution.status = "running"; execution.outcome = null; execution.failure = null;
    observe(execution, work);
  }
  return jsonValue(executionStatus(execution));
}

/** Copies the actual retained state without making failure or pending work look settled. */
function executionStatus(execution: InputExecution): GroupExecutionStatus {
  return { submissionId: execution.input.submissionId, chatId: execution.input.chatId, status: execution.status,
    outcome: execution.outcome, error: execution.status === "failed" ? String(execution.failure) : null };
}

/** Awaits actual cancellation and releases the retained cursor before native history truncation. */
export async function stopGroupForHistoryTruncate(chatId: string): Promise<void> {
  const execution = executions.get(chatId);
  if (execution === undefined) return;
  if (controller === null) throw new Error("Retained group execution has no controller");
  await controller.stopForHistoryTruncate(chatId, execution.input.submissionId);
  executions.delete(chatId);
}

/** Registers the actual exported input handler and package-local control channel without opening business storage. */
export function registerGroupExecutionHooks(): void {
  ToolPkg.registerChatInputHook({ id: "group-input-submit", function: onGroupInputSubmit });
  ToolPkg.ipc.on<unknown, ToolPkgTypes.JsonValue>("character-memory.group-execution",
    /** Decodes only messages entering through the external package IPC channel. */
    payload => groupExecutionRequest(decodeGroupExecutionRequest(payload)),
  );
}
