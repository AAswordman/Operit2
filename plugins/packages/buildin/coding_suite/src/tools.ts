/* METADATA
{
  "api_version": "2.0.0",
  "name": "coding_memory",
  "enabled_by_default": true,
  "display_name": {"zh":"编程记忆","en":"Coding memory"},
  "description": {"zh":"由当前编程助手显式检索、读取和维护项目记忆；每次工具调用会显示在对话详情中。","en":"Let the active coding assistant explicitly search, read and maintain project memory. Each call appears in conversation details."},
  "tools": [
    {"name":"search_memory","display":{"label":{"zh":"搜索项目记忆","en":"Search project memory"},"icon":"search"},"description":"Search the current workspace's durable project memory. On its first call, this tool imports any old .operit/coding-memory.md timeline verbatim into searchable, read-only archive/legacy records, with a persistent idempotency marker; it leaves the old file untouched and never reads it again after completion. Repeated or interrupted calls resume without duplicate records. Search only for missing facts. Set include_archived=true for legacy records. Results contain summaries and IDs; use read_memory for full records. The project scope comes from the active conversation and cannot be selected here.","parameters":[{"name":"query","type":"string","required":false,"description":"Relevant terms such as build script name, toolchain, or past decision"},{"name":"limit","type":"number","required":false,"description":"Maximum results, 1 to 50 (default 20)"},{"name":"offset","type":"number","required":false,"description":"Result offset for pagination (default 0)"},{"name":"include_archived","type":"boolean","required":false,"description":"Include superseded and archived records"}]},
    {"name":"read_memory","display":{"label":{"zh":"读取记忆详情","en":"Read memory details"},"icon":"description"},"description":"Read the full content of one current-project memory by ID returned from search_memory. Read only records relevant to the current task.","parameters":[{"name":"id","type":"string","required":true,"description":"Memory ID returned by search_memory"}]},
    {"name":"write_memory","display":{"label":{"zh":"保存项目记忆","en":"Save project memory"},"icon":"edit"},"description":"Required: title, summary, content, category, kind. Explicitly create or update one durable project memory based on verified work or an explicit user constraint. Store reusable workflows with exact scripts, prerequisites, paths, and verified outcomes; keep title and summary searchable. Imported archive/legacy records are read-only; create a separate curated record from any useful verified details. Do not save secrets, credentials, guesses, transient logs, or hidden reasoning. Reuse known content and versions. To update, pass the same id and expected_version from the record. Updates replace the full record content.","parameters":[{"name":"id","type":"string","required":false,"description":"Omit to create; provide an existing ID to update"},{"name":"expected_version","type":"number","required":false,"description":"Required when updating; exact version returned by search_memory/read_memory"},{"name":"title","type":"string","required":true,"description":"Short searchable title"},{"name":"summary","type":"string","required":true,"description":"One or two sentence directory summary; this may be injected into future prompts"},{"name":"content","type":"string","required":true,"description":"Full durable details, such as verified commands, prerequisites, paths, decisions, or constraints"},{"name":"category","type":"string","required":true,"description":"Use concise stable folders: 编译, 代码/<模块>, bug/未修复, bug/已修复, bug/待查验, 用户, 决策, 项目. Keep the title specific and do not make a one-record category."},{"name":"kind","type":"string","required":true,"description":"One of fact, constraint, decision, preference, experience, workflow, hypothesis"},{"name":"tags","type":"string","required":false,"description":"Comma-delimited search tags"},{"name":"importance","type":"number","required":false,"description":"Importance from 0 to 1; defaults to 0.5"},{"name":"pinned","type":"boolean","required":false,"description":"Pin genuinely important cross-task memory in the always-injected directory; keep pins selective"},{"name":"status","type":"string","required":false,"description":"active, superseded, or archived; defaults to active"}]},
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
    id?: string; expected_version?: number; title: string; summary: string; content: string; category: string;
    kind: string; tags?: string; importance?: number; pinned?: boolean; status?: string;
}): Promise<unknown> {
    const { expected_version: expectedVersion, ...rest } = params;
    return invoke("coding.memory.write", {
        ...rest,
        ...(expectedVersion === undefined ? {} : { expectedVersion }),
    });
}

export function memory_history(params: { id: string }): Promise<unknown> {
    return invoke("coding.memory.history", params);
}

export function delete_memory(params: { id: string; expected_version: number }): Promise<unknown> {
    return invoke("coding.memory.delete", params);
}
