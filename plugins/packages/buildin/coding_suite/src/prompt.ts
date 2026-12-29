import { config, join, memoryPath, MOSS_CHAT_ID, type Binding } from "./config";

/** Refreshes project context in the main runtime, including edits made since the last request. */
export async function composeContext(request: { binding: Binding }): Promise<string> {
    const settings = await config();
    const sections: string[] = [];
    if (settings.prompt.trim() !== "") sections.push(settings.prompt);
    if (request.binding.workspace !== null) {
        const path = join(request.binding.workspace, "AGENTS.md");
        const file = await Tools.Files.exists(path);
        if (file.exists) {
            if (file.isDirectory) throw new Error("Workspace AGENTS.md must be a file");
            sections.push("Project instructions (" + path + "):\n" + (await Tools.Files.read(path)).content);
        }
    }
    if (settings.memoryEnabled) {
        const path = memoryPath(request.binding);
        const file = await Tools.Files.exists(path);
        if (file.exists) {
            if (file.isDirectory) throw new Error("Project timeline must be a file");
            sections.push("Project timeline: " + path
                + "\nThe background worker appends existing conversation summaries here when the chat is summarized."
                + " Search it with grep/rg only when historical context is relevant; read matching sections and verify current facts. Do not load the whole file by default or overwrite past entries.");
        }
    }
    return sections.join("\n\n");
}

/** Prepends fresh coding instructions to the same system prompt used by character cards. */
export async function onCodingPrompt(event: ToolPkg.SystemPromptComposeHookEvent): Promise<ToolPkg.PromptHookObjectResult | null> {
    const payload = event.eventPayload;
    if (payload.toolsEnabled === false || payload.stage !== "compose_system_prompt_sections" || payload.promptFunctionType !== "CHAT" || !payload.chatId || payload.chatId === MOSS_CHAT_ID) return null;
    if (typeof payload.systemPrompt !== "string") throw new Error("Coding Suite requires the composed system prompt");
    const binding = promptBinding(payload.metadata);
    const content = await ToolPkg.ipc.call<{ binding: Binding }, string>("coding.context", { binding }, { targetRuntime: "main" });
    return content === "" ? null : { systemPrompt: content + "\n\n" + payload.systemPrompt };
}

/** Records the memory destination without changing the persisted model input. */
export async function onCodingBinding(event: ToolPkg.PromptFinalizeHookEvent): Promise<ToolPkg.PromptHookObjectResult | null> {
    const payload = event.eventPayload;
    if (payload.stage !== "before_send_to_model" || payload.promptFunctionType !== "CHAT" || !payload.chatId || payload.chatId === MOSS_CHAT_ID) return null;
    const binding = payload.toolsEnabled === false ? null : promptBinding(payload.metadata);
    await ToolPkg.ipc.call("coding.binding", { chatId: payload.chatId, binding }, { targetRuntime: "main" });
    return null;
}

/** Clears the previous destination on tool-free sends so later summaries cannot reach an old project. */
export async function recordBinding({ chatId, binding }: { chatId: string; binding: Binding | null }): Promise<void> {
    if (chatId === MOSS_CHAT_ID) return;
    const settings = await config();
    const previous = settings.bindings[chatId];
    if (previous?.base === binding?.base && previous?.workspace === binding?.workspace) return;
    const bindings = { ...settings.bindings };
    if (binding === null) delete bindings[chatId];
    else bindings[chatId] = binding;
    settings.bindings = bindings;
    await PluginConfig.flush(settings);
}

/** Resolves coding context from the same Host-owned roots used by file tools. */
function promptBinding(metadata: ToolPkg.HookMetadata | undefined): Binding {
    const workspace = metadata?.workspacePath;
    const output = metadata?.outputPath;
    if (workspace !== null && workspace !== undefined && (typeof workspace !== "string" || workspace === "")) throw new Error("Invalid workspace VFS path");
    return typeof workspace === "string" ? { base: workspace, workspace }
        : { base: requireOutputPath(output), workspace: null };
}

/** Requires the host's actual conversation output binding when no workspace is selected. */
function requireOutputPath(value: unknown): string {
    if (typeof value !== "string" || value === "") throw new Error("Coding Suite requires the host conversation output path");
    return value;
}
