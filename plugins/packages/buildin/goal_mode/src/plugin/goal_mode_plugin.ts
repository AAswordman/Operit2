import GoalPanelScreen from "../ui/goal_panel/index.ui.js";
import {
  GoalService,
  readSingleActiveChatViewAsync,
  registerGoalModeIpc,
  removeTrackedChatViewAsync,
  upsertTrackedChatViewAsync,
} from "../shared/goal_mode_ipc.js";
import { isGoalRuntime, type GoalTrackedChatView } from "../shared/goal_mode_state.js";

const GOAL_COMMAND_ID = "goal_mode_command";
const GOAL_COMMAND_NAME = "goal";
const GOAL_SLOT_ID = "goal_mode_above_input";
const GOAL_INPUT_MENU_HOOK_ID = "goal_mode_input_menu";
const GOAL_INPUT_SLOT_TOGGLE_ID = "goal_mode_input_slot";
const GOAL_CHAT_INPUT_HOOK_ID = "goal_mode_chat_input";
const MAX_GOAL_OBJECTIVE_LENGTH = 4000;
const reviewedMessageTimestamps = new Set<string>();

type GoalReviewDecision = "completed" | "incomplete" | "insufficient";

type GoalReviewResult = {
  decision: GoalReviewDecision;
  reason: string;
  missing: string;
};

/** Adds a non-empty supervision instruction to a composed prompt. */
function appendPrompt(base: string, extra: string): string {
  const normalizedBase = base.trim();
  const normalizedExtra = extra.trim();
  return normalizedBase ? `${normalizedBase}\n\n${normalizedExtra}` : normalizedExtra;
}

/** Builds the model-visible supervision instruction for an active task goal. */
function buildGoalPrompt(objective: string, useEnglish: boolean): string {
  if (useEnglish) {
    return [
      "An active task goal is attached to this chat.",
      `Goal: ${objective}`,
      "Keep working toward this goal across turns. Verify the requested result before declaring it complete.",
      "Return the actual work result in your response. Goal completion is checked separately after your response is persisted.",
    ].join("\n");
  }
  return [
    "当前聊天附带一个进行中的任务目标。",
    `目标：${objective}`,
    "你必须跨回合持续推进该目标，在确认结果真正完成前不得宣称完成。",
    "请直接在回复中给出实际工作结果。目标是否完成会在回复落库后由独立检查流程判断。",
  ].join("\n");
}

/** Builds the strict JSON request used to review one persisted assistant response. */
function buildGoalReviewPrompt(objective: string, response: string): string {
  return [
    "Review whether the assistant response completed the task goal.",
    "Return only one JSON object, with exactly these fields:",
    '{"decision":"completed|incomplete|insufficient","reason":"...","missing":"..."}',
    "Use completed only when the goal is actually fulfilled.",
    "Use incomplete when the response is understandable but still misses required work; explain the gap in reason and missing.",
    "Use insufficient when the response is too vague or incomplete to determine whether the goal is fulfilled.",
    `Goal: ${objective}`,
    `Assistant response: ${response}`,
  ].join("\n");
}

/** Parses and validates the three-state goal review response. */
function parseGoalReviewResult(text: string): GoalReviewResult {
  const parsed: unknown = JSON.parse(text.trim());
  if (typeof parsed !== "object" || parsed === null) {
    throw new Error("Goal review response must be a JSON object.");
  }
  const value = parsed as Record<string, unknown>;
  const decision = value.decision;
  if (decision !== "completed" && decision !== "incomplete" && decision !== "insufficient") {
    throw new Error("Goal review response has an invalid decision.");
  }
  if (typeof value.reason !== "string" || typeof value.missing !== "string") {
    throw new Error("Goal review response must include reason and missing strings.");
  }
  return { decision, reason: value.reason, missing: value.missing };
}

/** Completes the goal or sends a follow-up with the automatic-trigger placeholder without blocking the persisted-message hook. */
async function applyGoalReviewDecision(chatId: string, version: string, timestamp: number, review: GoalReviewResult): Promise<void> {
  const committedVersion = await GoalService.commitReview(chatId, version, timestamp, review.decision === "completed");
  if (committedVersion === null || review.decision === "completed") return;

  // A user or peer may have changed the goal while the durable checkpoint was being written.
  const current = await GoalService.reviewSnapshot(chatId);
  if (current === null || current.version !== committedVersion || current.goal.status !== "active") return;
  const message = review.decision === "incomplete"
    ? `请继续完成当前 Goal。复核结果：${review.reason}\n仍缺少：${review.missing}`
    : "请重新对照当前 Goal，逐项检查你刚才的结果是否真正完成目标。只补充实际缺失内容，并在最后明确说明仍未完成的部分。";
  void Tools.Chat.sendMessage({ kind: "submit", chatId, runtime: "main", input: { text: message, attachments: [], replyToMessageTimestamp: null }, turn: { kind: "execute", hideUserMessage: true }, notifyReply: false }).catch((error) => {
    void Tools.System.toast(`Goal follow-up failed: ${error instanceof Error ? error.message : String(error)}`);
  });
}

/** Reviews one persisted assistant response and applies the resulting goal transition. */
export async function onChatMessagePersisted(event: ToolPkg.ChatMessageHookEvent): Promise<void> {
  if (event.eventName !== "message_persisted") {
    return;
  }
  const payload = event.eventPayload;
  if (
    payload.sender !== "ai" ||
    typeof payload.chatId !== "string" ||
    typeof payload.timestamp !== "number" ||
    typeof payload.completedAt !== "number" ||
    payload.completedAt <= 0
  ) {
    return;
  }
  const response = payload.content?.trim();
  if (!response) {
    return;
  }
  const snapshot = await GoalService.reviewSnapshot(payload.chatId);
  if (snapshot === null || snapshot.goal.status !== "active") {
    return;
  }
  const { goal, version } = snapshot;
  const reviewKey = `${payload.chatId}:${payload.timestamp}`;
  if (
    (goal.lastReviewedMessageTimestamp !== undefined && payload.timestamp <= goal.lastReviewedMessageTimestamp) ||
    reviewedMessageTimestamps.has(reviewKey)
  ) {
    return;
  }
  reviewedMessageTimestamps.add(reviewKey);
  try {
    const result = await Tools.Chat.call({
      functionType: "CHAT",
      turns: [
        {
          kind: "SYSTEM",
          content: "You are a strict task-completion reviewer. Do not call tools.",
        },
        { kind: "USER", content: buildGoalReviewPrompt(goal.objective, response) },
      ],
      recordTokenUsage: false,
      enableThinking: false,
    });
    const review = parseGoalReviewResult(result.text);
    await applyGoalReviewDecision(payload.chatId, version, payload.timestamp, review);
  } finally {
    reviewedMessageTimestamps.delete(reviewKey);
  }
}

/** Resolves the single chat currently targeted by a slash command. */
async function requireActiveChatView(): Promise<GoalTrackedChatView | ToolPkg.CoreCommandResult> {
  const view = await readSingleActiveChatViewAsync();
  return view ?? {
    stderr: "No active chat view is available for /goal.",
    json: { ok: false, error: "chat_view_missing" },
  };
}

/** Distinguishes a command error result from a tracked chat view. */
function isCommandResult(value: GoalTrackedChatView | ToolPkg.CoreCommandResult): value is ToolPkg.CoreCommandResult {
  return "stdout" in value || "stderr" in value;
}

/** Builds the rejection result for an invalid one-message goal input. */
function buildGoalInputValidationResult(objective: string, useEnglish: boolean): ToolPkg.ChatInputHookObjectResult | null {
  if (!objective) {
    return { action: "Block", message: useEnglish ? "A task goal requires message text." : "请填写任务目标。" };
  }
  if (objective.length > MAX_GOAL_OBJECTIVE_LENGTH) {
    return {
      action: "Block",
      message: useEnglish
        ? `Task goal exceeds ${MAX_GOAL_OBJECTIVE_LENGTH} characters.`
        : `任务目标不能超过 ${MAX_GOAL_OBJECTIVE_LENGTH} 个字符。`,
    };
  }
  return null;
}

/** Executes Codex-compatible goal state commands for the active chat. */
export async function onGoalCommand(event: ToolPkg.CoreCommandHookEvent): Promise<ToolPkg.CoreCommandResult> {
  const args = event.eventPayload.args.map((arg) => arg.trim()).filter((arg) => arg !== "");
  const viewOrResult = await requireActiveChatView();
  if (isCommandResult(viewOrResult)) {
    return viewOrResult;
  }
  const chatId = viewOrResult.chatId;
  if (args.length === 0) {
    const goal = await GoalService.read(chatId);
    return {
      stdout: goal ? `Goal (${goal.status}): ${goal.objective}` : "No task goal is set.",
      json: { ok: true, chatId, goal },
    };
  }
  const command = args[0].toLowerCase();
  if (command === "clear" && args.length === 1) {
    await GoalService.clear(chatId);
    return { stdout: "Task goal cleared.", json: { ok: true, action: "clear", chatId } };
  }
  if (command === "pause" && args.length === 1) {
    const goal = await GoalService.status(chatId, "paused");
    return {
      stdout: goal ? "Task goal paused." : "No task goal is set.",
      json: { ok: goal !== null, action: "pause", chatId, goal },
    };
  }
  if (command === "resume" && args.length === 1) {
    const goal = await GoalService.status(chatId, "active");
    return {
      stdout: goal ? "Task goal resumed." : "No task goal is set.",
      json: { ok: goal !== null, action: "resume", chatId, goal },
    };
  }
  const objective = command === "edit" ? args.slice(1).join(" ") : args.join(" ");
  if (!objective) {
    return { stderr: "Goal objective is required.", json: { ok: false, error: "objective_required" } };
  }
  if (objective.length > MAX_GOAL_OBJECTIVE_LENGTH) {
    return {
      stderr: `Goal objective exceeds ${MAX_GOAL_OBJECTIVE_LENGTH} characters.`,
      json: { ok: false, error: "objective_too_long" },
    };
  }
  const goal = await GoalService.set(chatId, objective);
  return {
    stdout: command === "edit" ? "Task goal updated." : "Task goal set.",
    json: { ok: true, action: command === "edit" ? "edit" : "set", chatId, goal },
  };
}

/** Tracks the chat view targeted by goal commands and Compose DSL panels. */
export async function onChatViewEvent(event: ToolPkg.ChatViewHookEvent): Promise<void> {
  const payload = event.eventPayload;
  const viewId = payload.viewId;
  const chatId = payload.chatId;
  const runtime = payload.runtime;
  if (typeof viewId !== "string" || typeof chatId !== "string" || !isGoalRuntime(runtime)) {
    return;
  }
  if (event.eventName === "view_closed") {
    await removeTrackedChatViewAsync(runtime, viewId);
    return;
  }
  const title = payload.title;
  if (typeof title !== "string") {
    return;
  }
  await upsertTrackedChatViewAsync({
    viewId,
    chatId,
    runtime,
    title,
    updatedAt: Date.now(),
  });
}

/** Creates and toggles the one-message goal input control in the chat input menu. */
export async function onInputMenuToggle(
  event: ToolPkg.InputMenuToggleHookEvent
): Promise<ToolPkg.InputMenuToggleObjectResult | null> {
  const payload = event.eventPayload;
  const action = payload.action;
  const chatId = payload.chatId;
  if ((action !== "create" && action !== "toggle") || chatId === undefined) {
    return null;
  }
  const enabled = await GoalService.inputEnabled(chatId);
  if (action === "create") {
    return {
      toggles: [
        {
          id: GOAL_INPUT_SLOT_TOGGLE_ID,
          title: payload.useEnglish === true ? "Task goal" : "任务目标",
          description: payload.useEnglish === true
            ? "Use the next message as this chat's task goal."
            : "将下一条消息作为当前聊天的任务目标。",
          icon: Icons.Assignment,
          isChecked: enabled,
          slot: "general",
        },
      ],
    };
  }
  if (payload.toggleId === GOAL_INPUT_SLOT_TOGGLE_ID) {
    await GoalService.setInput(chatId, !enabled);
  }
  return null;
}

/** Establishes a goal from the armed chat input and closes its one-message slot. */
export async function onChatInput(
  event: ToolPkg.ChatInputHookEvent
): Promise<ToolPkg.ChatInputHookObjectResult | null> {
  const payload = event.eventPayload;
  const chatId = payload.chatId;
  if (chatId === undefined) return null;
  if (event.eventName === "submit_requested") {
    const validation = buildGoalInputValidationResult((payload.text ?? "").trim(), payload.useEnglish === true);
    // Valid text is accepted in either mode, without entering the route or storage bridge.
    if (!validation) return null;
    return (await GoalService.inputEnabled(chatId)) ? validation : null;
  }
  if (event.eventName === "submitted" && await GoalService.inputEnabled(chatId)) {
    await GoalService.set(chatId, (payload.text ?? "").trim());
    await GoalService.setInput(chatId, false);
  }
  return null;
}

/** Adds active goal supervision immediately before the model request. */
export async function onPromptFinalize(
  event: ToolPkg.PromptFinalizeHookEvent
): Promise<ToolPkg.PromptHookObjectResult | null> {
  const payload = event.eventPayload;
  const stage = payload.stage === undefined ? event.eventName : payload.stage;
  if (stage !== "before_send_to_model" || payload.chatId === undefined || payload.preparedHistory === undefined) {
    return null;
  }
  const goal = await GoalService.read(payload.chatId);
  if (!goal || goal.status !== "active") {
    return null;
  }
  const instruction = buildGoalPrompt(goal.objective, payload.useEnglish === true);
  const history = payload.preparedHistory.slice();
  const systemIndex = history.findIndex((turn) => turn.kind === "SYSTEM");
  if (systemIndex < 0) {
    history.unshift({ kind: "SYSTEM", content: instruction });
  } else {
    history[systemIndex] = {
      ...history[systemIndex],
      content: appendPrompt(history[systemIndex].content, instruction),
    };
  }
  return { preparedHistory: history };
}

/** Public goal operations use the same routed durable owner as native goal controls. */
export async function goalRead(event: ToolPkg.PublicApiEvent<{ chatId: string }>) {
  if (typeof event.payload?.chatId !== "string" || !event.payload.chatId.trim()) throw new Error("chatId is required");
  return GoalService.read(event.payload.chatId);
}
export async function goalCreate(event: ToolPkg.PublicApiEvent<{ chatId: string; objective: string }>) {
  const { chatId, objective } = event.payload ?? {};
  if (typeof chatId !== "string" || !chatId.trim() || typeof objective !== "string" || !objective.trim() || objective.length > MAX_GOAL_OBJECTIVE_LENGTH) throw new Error("A chatId and objective of at most 4000 characters are required");
  const existing = await GoalService.read(chatId);
  if (existing !== null && existing.status !== "completed") throw new Error("This chat already has an unfinished goal");
  return GoalService.set(chatId, objective);
}
export async function goalStatus(event: ToolPkg.PublicApiEvent<{ chatId: string; status: "active" | "paused" | "completed" }>) {
  const { chatId, status } = event.payload ?? {};
  if (typeof chatId !== "string" || !chatId.trim() || (status !== "active" && status !== "paused" && status !== "completed")) throw new Error("Invalid goal status request");
  return GoalService.status(chatId, status);
}

registerGoalModeIpc();

/** Registers goal commands, supervision hooks, and the composer panel. */
export function registerToolPkg(): boolean {
  ToolPkg.registerApi({ name: "goal.read", function: goalRead });
  ToolPkg.registerApi({ name: "goal.create", function: goalCreate });
  ToolPkg.registerApi({ name: "goal.status", function: goalStatus });
  ToolPkg.registerCoreCommand({
    id: GOAL_COMMAND_ID,
    name: GOAL_COMMAND_NAME,
    title: { zh: "任务目标", en: "Task Goal" },
    description: { zh: "设置、查看、暂停、恢复、编辑或清除当前聊天的任务目标。", en: "Set, view, pause, resume, edit, or clear the current chat task goal." },
    usage: "/goal [objective|edit <objective>|pause|resume|clear]",
    function: onGoalCommand,
  });
  ToolPkg.registerInputMenuTogglePlugin({
    id: GOAL_INPUT_MENU_HOOK_ID,
    function: onInputMenuToggle,
  });
  ToolPkg.registerChatInputHook({ id: GOAL_CHAT_INPUT_HOOK_ID, function: onChatInput });
  ToolPkg.registerChatViewHook({ id: "goal_mode_chat_view", function: onChatViewEvent });
  ToolPkg.registerChatMessageHook({ id: "goal_mode_message_persisted", function: onChatMessagePersisted });
  ToolPkg.registerPromptFinalizeHook({ id: "goal_mode_prompt_finalize", function: onPromptFinalize });
  ToolPkg.registerPromptEstimateFinalizeHook({ id: "goal_mode_prompt_estimate", function: onPromptFinalize });
  ToolPkg.registerChatComposerSlot({
    id: GOAL_SLOT_ID,
    slot: "above_input",
    screen: GoalPanelScreen,
    order: -100,
    keepAlive: true,
  });
  return true;
}
