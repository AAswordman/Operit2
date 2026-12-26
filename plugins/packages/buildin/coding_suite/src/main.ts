import screen from "./settings.ui.js";
import memoryScreen, { MEMORY_DETAIL_ROUTE, MemoryDetailScreen } from "./memory.ui.js";
import { config } from "./config";
import { recall, onCodingEstimate, composeContext, recordBinding, onCodingPrompt, onCodingBinding } from "./prompt";
import { browserRead, memoryScopes, transferMemory, deleteMemory, browseMemory, memoryHistory, readMemory, searchMemory, writeMemory } from "./memory";

export { onCodingEstimate, onCodingPrompt, onCodingBinding } from "./prompt";

ToolPkg.ipc.on("coding.recall", recall);
ToolPkg.ipc.on("coding.context", composeContext);
ToolPkg.ipc.on("coding.binding", recordBinding);
ToolPkg.ipc.on("coding.unbind", async ({chatId}: {chatId: string}) => {
    const settings = await config();
    if (!settings.bindings[chatId]) return;
    const bindings = {...settings.bindings};
    delete bindings[chatId];
    settings.bindings = bindings;
    await PluginConfig.flush(settings);
});
ToolPkg.ipc.on("coding.memory.delete", deleteMemory);
ToolPkg.ipc.on("coding.memory.scopes", memoryScopes);
ToolPkg.ipc.on("coding.memory.transfer", transferMemory);
ToolPkg.ipc.on("coding.memory.browserRead", browserRead);
ToolPkg.ipc.on("coding.memory.search", searchMemory);
ToolPkg.ipc.on("coding.memory.browse", browseMemory);
ToolPkg.ipc.on("coding.memory.read", readMemory);
ToolPkg.ipc.on("coding.memory.write", writeMemory);
ToolPkg.ipc.on("coding.memory.history", memoryHistory);
ToolPkg.ipc.on("coding.settings", settingsRequest);

/** Reads and edits the plain prompt independently from character-card configuration. */
export async function settingsRequest(request: { action: "read" | "save"; prompt?: string; memoryEnabled?: boolean }) {
    const settings = await config();
    if (request.action === "save") {
        if (typeof request.prompt !== "string" || typeof request.memoryEnabled !== "boolean") throw new Error("Invalid coding settings");
        settings.prompt = request.prompt;
        settings.memoryEnabled = request.memoryEnabled;
        await PluginConfig.flush(settings);
    } else if (request.action !== "read") throw new Error("Unknown coding settings action");
    return { prompt: settings.prompt, memoryEnabled: settings.memoryEnabled,
        legacyPending: settings.jobs.length };
}

/** Registers a coding environment whose activation suspends the character dependency graph. */
export function registerToolPkg(): boolean {
    ToolPkg.registerSystemPromptComposeHook({ id: "coding-prompt", function: onCodingPrompt });
    ToolPkg.registerPromptEstimateFinalizeHook({ id: "coding-estimate", function: onCodingEstimate });
    ToolPkg.registerPromptFinalizeHook({ id: "coding-binding", function: onCodingBinding });
    const route = "toolpkg:com.operit.coding_suite:ui:settings";
    const title = { zh: "编程套装", en: "Coding Suite", ru: "Инструменты разработки" };
    ToolPkg.registerUiRoute({ id: "settings", route, title, runtime: "compose_dsl", screen });
    ToolPkg.registerNavigationEntry({ id: "coding-settings", route, title, surface: "toolbox", icon: "Code", order: 160 });
    ToolPkg.registerNavigationEntry({ id: "coding-settings-sidebar", route, title, surface: "main_sidebar_plugins", icon: "Code", order: 160 });
    // Keep the registration route local to the main entry. The registration
    // loader resolves screen modules lazily, so imported route constants can
    // be undefined while navigation entries are validated.
    const memoryRoute = "toolpkg:com.operit.coding_suite:ui:memory";
    const memoryTitle = { zh: "记忆", en: "Memory", ru: "Память" };
    ToolPkg.registerUiRoute({ id: "memory", route: memoryRoute, title: memoryTitle, runtime: "compose_dsl", keepAlive: true, screen: memoryScreen });
    ToolPkg.registerUiRoute({ id: "memory-detail", route: MEMORY_DETAIL_ROUTE, title: { zh: "记忆详情", en: "Memory details", ru: "Подробности памяти" }, runtime: "compose_dsl", screen: MemoryDetailScreen });
    ToolPkg.registerNavigationEntry({ id: "coding-memory-sidebar-tab", route: memoryRoute, title: memoryTitle, surface: "chat_sidebar_tabs", icon: "Memory", order: 160, params: {} });
    ToolPkg.registerNavigationEntry({ id: "coding-memory-library", route: memoryRoute, title: { zh: "编程记忆", en: "Coding memory" }, surface: "toolbox", icon: "Memory", order: 161 });
    return true;
}
