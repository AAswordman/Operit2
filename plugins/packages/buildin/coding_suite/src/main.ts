import screen from "./settings.ui.js";
import { config } from "./config";
import { composeContext, recordBinding, onCodingPrompt, onCodingBinding } from "./prompt";
import { enqueueMemory, runMemoryJob, retryMemoryJobs } from "./memory";

export { onCodingPrompt, onCodingBinding } from "./prompt";

ToolPkg.ipc.on("coding.context", composeContext);
ToolPkg.ipc.on("coding.binding", recordBinding);
ToolPkg.ipc.on("coding.memory.enqueue", enqueueMemory);
ToolPkg.ipc.on("coding.memory.tick", runMemoryJob);
ToolPkg.ipc.on("coding.settings", settingsRequest);

/** Reads and edits the plain prompt independently from character-card configuration. */
export async function settingsRequest(request: { action: "read" | "save" | "retry"; prompt?: string; memoryEnabled?: boolean }) {
    const settings = await config();
    if (request.action === "save") {
        if (typeof request.prompt !== "string" || typeof request.memoryEnabled !== "boolean") throw new Error("Invalid coding settings");
        settings.prompt = request.prompt;
        settings.memoryEnabled = request.memoryEnabled;
        await PluginConfig.flush(settings);
    } else if (request.action === "retry") await retryMemoryJobs();
    else if (request.action !== "read") throw new Error("Unknown coding settings action");
    return { prompt: settings.prompt, memoryEnabled: settings.memoryEnabled,
        pending: settings.jobs.length, errors: settings.jobs.filter(job => job.error !== null).map(job => job.error) };
}

/** Forwards only the generated summary body, excluding the host's conversation review. */
export async function onCodingMessage(event: ToolPkg.ChatMessageHookEvent): Promise<void> {
    const { sender, parts, chatId, timestamp, selectedVariantIndex } = event.eventPayload;
    if (event.eventName !== "message_persisted" || sender !== "summary" || !Array.isArray(parts)) return;
    const body = parts[0];
    if (!body || typeof body !== "object" || Array.isArray(body) || body.partId !== "summary-body"
        || typeof body.content !== "string" || !body.content.trim()) return;
    if (!chatId || typeof timestamp !== "number" || typeof selectedVariantIndex !== "number") throw new Error("Missing persisted summary identity");
    await ToolPkg.ipc.call("coding.memory.enqueue", { chatId, timestamp, variant: selectedVariantIndex, summary: body.content.trim() }, { targetRuntime: "main" });
}

/** Runs the background worker through the same single owner used by prompt and UI requests. */
export async function onCodingClock(): Promise<void> {
    await ToolPkg.ipc.call("coding.memory.tick", {}, { targetRuntime: "main" });
}

/** Registers a coding environment whose activation suspends the character dependency graph. */
export function registerToolPkg(): boolean {
    ToolPkg.registerSystemPromptComposeHook({ id: "coding-prompt", function: onCodingPrompt });
    ToolPkg.registerPromptFinalizeHook({ id: "coding-binding", function: onCodingBinding });
    ToolPkg.registerChatMessageHook({ id: "coding-memory-enqueue", function: onCodingMessage });
    ToolPkg.registerHostEventHook({ id: "coding-memory-worker", source: "interval", trigger: { kind: "interval", intervalMs: 60000 }, function: onCodingClock });
    const route = "toolpkg:com.operit.coding_suite:ui:settings";
    const title = { zh: "编程套装", en: "Coding Suite", ru: "Инструменты разработки" };
    ToolPkg.registerUiRoute({ id: "settings", route, title, runtime: "compose_dsl", screen });
    ToolPkg.registerNavigationEntry({ id: "coding-settings", route, title, surface: "toolbox", icon: "Code", order: 160 });
    ToolPkg.registerNavigationEntry({ id: "coding-settings-sidebar", route, title, surface: "main_sidebar_plugins", icon: "Code", order: 160 });
    return true;
}
