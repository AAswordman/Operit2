import { config, memoryPath, MOSS_CHAT_ID, type MemoryJob } from "./config";

let running = false;

/** Captures an existing conversation summary and its destination for an append-only write. */
export async function enqueueMemory(source: Pick<MemoryJob, "chatId" | "timestamp" | "variant" | "summary">): Promise<void> {
    if (source.chatId === MOSS_CHAT_ID) return;
    const settings = await config();
    const binding = settings.bindings[source.chatId];
    if (!settings.memoryEnabled || !binding) return;
    const id = encodeURIComponent(source.chatId) + ":" + source.timestamp + ":" + source.variant;
    if (settings.jobs.some(job => job.id === id)) return;
    settings.jobs = [...settings.jobs, { ...source, id, path: memoryPath(binding), error: null }];
    await PluginConfig.flush(settings);
}

/** Recognizes only a complete append receipt, preserving older entries and duplicate text. */
async function appended(job: MemoryJob): Promise<boolean> {
    if (!(await Tools.Files.exists(job.path)).exists) return false;
    const marker = "<!-- operit-coding-entry:" + job.id + " -->";
    const pattern = "^" + marker.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") + "$";
    const result = await Tools.Files.grep(job.path, pattern, { max_results: 1, context_lines: 0 });
    return result.matches.length > 0;
}

/** Appends the queued body once, including after an interrupted queue checkpoint. */
async function processJob(job: MemoryJob): Promise<void> {
    const settings = await config();
    if (!(await appended(job))) {
        const directory = job.path.slice(0, job.path.lastIndexOf("/"));
        const mkdir = await Tools.Files.mkdir(directory, true);
        if (!mkdir.successful) throw new Error(mkdir.details);
        const entry = "\n## " + new Date(job.timestamp).toISOString() + " · " + job.chatId + " · revision " + job.variant
            + "\n\n" + job.summary + "\n\n<!-- operit-coding-entry:" + job.id + " -->\n";
        const written = await Tools.Files.write(job.path, entry, true);
        if (!written.operation.successful) throw new Error(written.operation.details);
    }
    settings.jobs = settings.jobs.filter(item => item.id !== job.id);
    await PluginConfig.flush(settings);
}

/** Advances one durable write per Host clock without delaying the foreground conversation. */
export async function runMemoryJob(): Promise<void> {
    if (running) return;
    running = true;
    try {
        const settings = await config();
        if (!settings.memoryEnabled) return;
        const job = settings.jobs.find(item => item.error === null);
        if (!job) return;
        try { await processJob(job); }
        catch (error) {
            const message = error instanceof Error ? error.message : String(error);
            settings.jobs = settings.jobs.map(item => item.id === job.id ? { ...item, error: message } : item);
            await PluginConfig.flush(settings);
            await Tools.System.toast("编程记忆写入失败：" + message + "。可在编程套装设置中重试。");
        }
    } finally { running = false; }
}

/** Marks failed file writes for retry on the next clock. */
export async function retryMemoryJobs(): Promise<void> {
    const settings = await config();
    settings.jobs = settings.jobs.map(job => ({ ...job, error: null }));
    await PluginConfig.flush(settings);
}
