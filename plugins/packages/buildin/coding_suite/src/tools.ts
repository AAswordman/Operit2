/* METADATA
{
  "api_version": "2.0.0",
  "name": "coding_memory",
  "enabled_by_default": true,
  "display_name": {"zh":"编程记忆","en":"Coding memory"},
  "description": {"zh":"由当前编程助手显式检索、读取和维护项目记忆；每次工具调用会显示在对话详情中。","en":"Let the active coding assistant explicitly search, read and maintain project memory. Each call appears in conversation details."},
  "tools": [
    {"name":"search_memory","display":{"label":{"zh":"搜索项目记忆","en":"Search project memory"},"icon":"search"},"description":"Find project workflows by task, file or symbol before guessing a command or environment. Active matching summaries only by default. First search archives the old timeline once. Use include_archived for cleanup or historical lookup.","parameters":[{"name":"query","type":"string","required":false,"description":"Relevant terms such as build script name, toolchain, or past decision"},{"name":"limit","type":"number","required":false,"description":"Maximum results, 1 to 50 (default 6)"},{"name":"offset","type":"number","required":false,"description":"Result offset for pagination (default 0)"},{"name":"include_archived","type":"boolean","required":false,"description":"Include superseded and archived records"}]},
    {"name":"read_memory","display":{"label":{"zh":"读取记忆详情","en":"Read memory details"},"icon":"description"},"description":"Read a relevant project record by ID from the injected index or search. Check exact terminal, privilege, working directory and command before execution. Avoid repeating a read when the full current version is already available.","parameters":[{"name":"id","type":"string","required":true,"description":"Memory ID returned by search_memory"}]},
    {"name":"write_memory","display":{"label":{"zh":"保存项目记忆","en":"Save project memory"},"icon":"edit"},"description":"Save a reusable procedure, verified project fact, credential LOCATION or long-term rule immediately. Never store secret values, one-off change requests, progress or hypotheses. Create with title, category, kind, when_to_use and content. For a correction pass id, expected_version and ONLY changed fields. Replace the full content when changing it. Archive obsolete records with status=archived.","parameters":[{"name":"id","type":"string","required":false,"description":"Omit to create; provide an existing ID to update"},{"name":"expected_version","type":"number","required":false,"description":"Required when updating; exact version returned by search_memory/read_memory"},{"name":"title","type":"string","required":false,"description":"Short searchable title"},{"name":"when_to_use","type":"string","required":false,"description":"Required on creation. Concrete future trigger, e.g. 打包 Android APK 或运行编译脚本."},{"name":"summary","type":"string","required":false,"description":"Optional directory summary. Defaults to an excerpt from content."},{"name":"content","type":"string","required":false,"description":"Full durable details, such as verified commands, prerequisites, paths, decisions, or constraints"},{"name":"category","type":"string","required":false,"description":"Reusable topic folder such as 编译, 发布, 环境, 代码/模块 or 规范."},{"name":"kind","type":"string","required":false,"description":"workflow, constraint, preference, fact, experience or decision. For builds store actual shell, privilege, working directory and exact script."},{"name":"tags","type":"string","required":false,"description":"Comma-delimited search tags"},{"name":"importance","type":"number","required":false,"description":"Importance from 0 to 1; defaults to 0.5"},{"name":"pinned","type":"boolean","required":false,"description":"Pin genuinely important cross-task memory in the always-injected directory; keep pins selective"},{"name":"status","type":"string","required":false,"description":"active, superseded, or archived; defaults to active"}]},
    {"name":"delete_memory","display":{"label":{"zh":"删除项目记忆","en":"Delete project memory"},"icon":"delete"},"description":"Delete an obsolete or duplicate memory and revisions after reading it.","parameters":[{"name":"id","type":"string","required":true,"description":"Record ID"},{"name":"expected_version","type":"number","required":true,"description":"Latest record version"}]},
    {"name":"memory_history","display":{"label":{"zh":"查看记忆修订","en":"View memory history"},"icon":"history"},"description":"Inspect prior saved versions of a project memory when resolving conflicting or outdated details.","parameters":[{"name":"id","type":"string","required":true,"description":"Memory ID returned by search_memory"}]}
  ]
}
*/

function chatId(): string {
    const id = getChatId();
    if (typeof id !== "string" || id === "") throw new Error("Coding memory requires an active conversation");
    return id;
}

function invoke<T>(channel: string, request: object): Promise<T> {
    const payload: Record<string, unknown> = { ...request, chatId: chatId() };
    return ToolPkg.ipc.call<Record<string, unknown>, T>(channel, payload, { targetRuntime: "main" });
}

export function search_memory(params: { query?: string; limit?: number; offset?: number; include_archived?: boolean }): Promise<unknown> {
    return invoke("coding.memory.search", { ...params, includeArchived: params.include_archived ?? false });
}

export function read_memory(params: { id: string }): Promise<unknown> {
    return invoke("coding.memory.read", params);
}

export function write_memory(params: {
    id?: string; expected_version?: number; title?: string; summary?: string; content?: string; category?: string;
    when_to_use?: string;
    kind?: string; tags?: string; importance?: number; pinned?: boolean; status?: string;
}): Promise<unknown> {
    const { expected_version: expectedVersion, when_to_use: whenToUse, ...rest } = params;
    return invoke("coding.memory.write", {
        ...rest,
        ...(whenToUse === undefined ? {} : { whenToUse }),
        ...(expectedVersion === undefined ? {} : { expectedVersion }),
    });
}

export function memory_history(params: { id: string }): Promise<unknown> {
    return invoke("coding.memory.history", params);
}

export function delete_memory(params: { id: string; expected_version: number }): Promise<unknown> {
    return invoke("coding.memory.delete", params);
}
