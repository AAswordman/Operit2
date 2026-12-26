import Screen from "./ui/panel.ui.js";
import Conversation from "./ui/conversation.ui.js";
import Settings from "./ui/settings.ui.js";
import { CONVERSATION_ROUTE } from "./ui/shared.js";
import { receive, registerService } from "./service.js";

registerService();

/** Public dependency entry uses the same validated owner as native tools. */
export async function agentRequest(event: ToolPkg.PublicApiEvent<unknown>) { return receive(event.payload); }

/** Registers the same platform-independent composer contribution for every supported chat input style. */
export function registerToolPkg(): boolean {
  ToolPkg.registerSystemPromptComposeHook?.({ id: "team-inbox", function: teamPrompt });
  ToolPkg.registerApi({ name: "agents.request", function: agentRequest });
  ToolPkg.registerUiRoute({ id: "conversation", route: CONVERSATION_ROUTE, runtime: "compose_dsl", screen: Conversation,
    keepAlive: true, title: { zh: "子代理会话", en: "Subagent conversation" } });
  ToolPkg.registerNavigationEntry({ id: "conversation", route: CONVERSATION_ROUTE, surface: "workspace",
    title: { zh: "子代理会话", en: "Subagent conversation" }, icon: "account_tree" });
  ToolPkg.registerChatComposerSlot({ id: "subagents", slot: "above_input", screen: Screen, order: 20, keepAlive: true });
  ToolPkg.registerToolboxUiModule({ id: "subagents_settings", runtime: "compose_dsl", screen: Settings, params: {}, title: { zh: "子代理设置", en: "Subagent Settings" } });
  return true;
}

/** Proves that the package main module can execute without creating conversations or tasks. */
export function test_connection(): { passed: boolean } {
  return { passed: true };
}

/** Checks the actual Chat SDK through a read-only host operation without starting model generation. */
export async function test_tool_call(): Promise<{ passed: boolean; message: string }> {
  const stream = Tools.Chat.watchExtensions({})[Symbol.asyncIterator]();
  try {
    if ((await stream.next()).done) throw new Error("Chat metadata stream ended before initialization");
  } finally { await stream.return?.(); }
  return { passed: true, message: "Chat SDK read succeeded. Model execution requires an explicit spawn_agent task." };
}

export async function teamPrompt(event: ToolPkg.SystemPromptComposeHookEvent): Promise<ToolPkg.PromptHookObjectResult | null> {
  const p = event.eventPayload;
  if (p.stage !== "compose_system_prompt_sections" || p.promptFunctionType !== "CHAT" || !p.chatId || typeof p.systemPrompt !== "string") return null;
  try {
    const hint = await ToolPkg.ipc.call<unknown, string>("subagents.capacity", {action:"team", self:p.chatId, request:{action:"prompt"}}, {targetRuntime:"main"});
    return hint ? {systemPrompt:p.systemPrompt + "\n\n" + hint} : null;
  } catch (error) { console.error("[subagents] inbox unavailable", error); return null; }
}
