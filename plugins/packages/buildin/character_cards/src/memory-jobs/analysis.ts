import type { CharacterRepository } from "../canonical";
import type { Memory, MemoryChatMessage, MemoryExtractionResult, MemorySettings } from "../model";
import { assertNumber, assertObject, assertString, assertStrings, requireName } from "../validation";
import { MEMORY_SEARCH_THRESHOLD } from "../memory-search";
import { lowValueText } from "../memory-quality";
import { extractionTemplate } from "./prompt-template";
import { readMessages, readChatMetadata, requireMessageOwner } from "./chat";

interface Entity { title: string; content: string; tags: string[]; folder_path: string; alias_for?: string | null }
interface Update { title: string; content: string; reason: string; credibility?: number | null; importance?: number | null }
interface Merge { source_titles: string[]; title: string; content: string; tags: string[]; folder_path: string; reason: string }
interface Link { source: string; target: string; type: string; description: string; weight: number }
interface Analysis { main: Entity | null; new: Entity[]; update: Update[]; merge: Merge[]; links: Link[]; profile_markdown?: string | null; skipped: number }

/** Parses one model JSON payload, ignoring emitted reasoning blocks and surrounding prose while still requiring valid JSON. */
export function parseModelJson(text: string): unknown {
  assertString(text, "model output");
  const cleaned = text.replace(/<think(?:ing)?\b[^>]*>[\s\S]*?<\/think(?:ing)?>/giu, " ").trim();
  const fence = /```(?:json)?\s*([\s\S]*?)```/u.exec(cleaned);
  const payload = (fence === null ? cleaned : fence[1]).trim();
  try { return JSON.parse(payload); }
  catch (error) {
    const start = payload.indexOf("{"), end = payload.lastIndexOf("}");
    if (start < 0 || end <= start) throw error;
    return JSON.parse(payload.slice(start, end + 1));
  }
}

/** Checks each required named field before any domain record is modified. */
function entity(value: unknown, alias: boolean): asserts value is Entity {
  assertObject(value, "analysis entity"); requireName(value.title, "entity title"); requireName(value.content, "entity content"); assertStrings(value.tags, "entity tags"); assertString(value.folder_path, "entity folder");
  if (alias && value.alias_for !== undefined && value.alias_for !== null) requireName(value.alias_for, "alias target");
}

/** Validates a new entity including its explicitly optional exact alias target. */
function newEntity(value: unknown): asserts value is Entity { entity(value, true); }

/** Validates all complete fields for one named memory update. */
function update(value: unknown): asserts value is Update {
  assertObject(value, "memory update"); requireName(value.title, "update title"); requireName(value.content, "update content"); assertString(value.reason, "update reason");
  for (const key of ["credibility", "importance"] as const) if (value[key] !== undefined && value[key] !== null) assertNumber(value[key], key, 0, 1);
}

/** Validates an explicit merge including every required source title. */
function merge(value: unknown): asserts value is Merge {
  assertObject(value, "memory merge"); assertStrings(value.source_titles, "merge sources"); if (value.source_titles.length === 0) throw new Error("Memory merge requires source titles");
  for (const title of value.source_titles) requireName(title, "merge source title");
  entity(value, false); assertString(value.reason, "merge reason");
}

/** Validates a real named relationship before resolving either endpoint. */
function link(value: unknown): asserts value is Link {
  assertObject(value, "memory relationship"); for (const key of ["source", "target", "type"] as const) requireName(value[key], key);
  assertString(value.description, "relationship description"); assertNumber(value.weight, "relationship weight", 0, 1);
}

/** Collects only complete model-authored items so one malformed field cannot discard the rest of the analysis. */
function objectArray<T>(value: unknown, check: (item: unknown) => asserts item is T, skipped: { count: number }): T[] {
  if (!Array.isArray(value)) return [];
  const result: T[] = [];
  for (const item of value) try { check(item); result.push(item); } catch { skipped.count += 1; }
  return result;
}

/** Validates the transferred protocol; explicit {} is the no-reusable-facts result and malformed items are skipped. */
function analysis(value: unknown): Analysis | null {
  assertObject(value, "memory analysis"); if (Object.keys(value).length === 0) return null;
  const skipped = { count: 0 };
  let main: Entity | null = null;
  if (value.main !== null && value.main !== undefined) try { entity(value.main, false); main = value.main; } catch { skipped.count += 1; }
  const result: Analysis = { main, new: objectArray(value.new, newEntity, skipped), update: objectArray(value.update, update, skipped),
    merge: objectArray(value.merge, merge, skipped), links: objectArray(value.links, link, skipped), skipped: 0 };
  if (result.new.length > 5) throw new Error("Memory extraction exceeds the five-entity gate");
  if (Object.prototype.hasOwnProperty.call(value, "profile_markdown")) {
    if (value.profile_markdown === null) result.profile_markdown = null;
    else if (typeof value.profile_markdown === "string") result.profile_markdown = value.profile_markdown;
    else skipped.count += 1;
  }
  result.skipped = skipped.count;
  return result;
}

/** Removes complete internal blocks and suppresses unfinished bodies, preserving authored text outside them. */
function memorySourceText(text: string): string {
  const tags = /<(\/?)(attachment|workspace_attachment|memory|memory_context|meta|think|thinking|image_link|audio_link|video_link|media_link)(?=[\s/>]|$)[^>]*(?:>|$)/giu;
  const stack: string[] = [];
  let result = "", cursor = 0;
  for (const match of text.matchAll(tags)) {
    const name = match[2].toLowerCase(), end = match.index + match[0].length;
    if (match[1] === "/") {
      if (stack.length === 0 || stack[stack.length - 1] !== name) continue;
      stack.pop();
      if (stack.length === 0) cursor = end;
    } else {
      if (stack.length === 0) result += text.slice(cursor, match.index) + " ";
      if (!/\/\s*>$/u.test(match[0])) stack.push(name);
      else if (stack.length === 0) cursor = end;
    }
  }
  return result + (stack.length === 0 ? text.slice(cursor) : "");
}

/** Removes attachments and execution metadata before applying memory retrieval budgets. */
function normalizeCandidateSearchText(text: string, limit: number): string {
  return memorySourceText(text)
    .replace(/<tool(?:_[A-Za-z0-9_]+)?\b[^>]*>[\s\S]*?<\/tool(?:_[A-Za-z0-9_]+)?>/giu, " ")
    .replace(/<tool_result(?:_[A-Za-z0-9_]+)?\b[^>]*>[\s\S]*?<\/tool_result(?:_[A-Za-z0-9_]+)?>/giu, " ")
    .replace(/https?:\/\/\S+/gu, " ")
    .replace(/[\s`*_#>]+/gu, " ").trim().slice(0, limit);
}

/** Builds a bounded question, answer, and recent-context retrieval query. */
export function buildCandidateSearchQuery(messages: MemoryChatMessage[]): string {
  const recentFirst = [...messages].reverse();
  const user = recentFirst.find(
    /** Selects the last actual user question in chronological history. */
    message => message.sender === "user",
  );
  const assistant = recentFirst.find(
    /** Selects the last actual assistant answer in chronological history. */
    message => message.sender === "ai" || message.sender === "assistant",
  );
  const question = user === undefined ? "" : normalizeCandidateSearchText(user.content, 500);
  const solution = assistant === undefined ? "" : normalizeCandidateSearchText(assistant.content, 180);
  const context = normalizeCandidateSearchText(messages.slice(-12).map(
    /** Includes only message text in the shared recent-context budget. */
    message => message.content,
  ).join("\n"), 1200);
  return [question, solution, context].filter(
    /** Omits absent conversation components from the retrieval query. */
    value => value !== "",
  ).join("\n");
}

/** Keeps authored conversation text while excluding attachments, internal metadata, thoughts and tool-result bodies. */
function cleanMessage(message: MemoryChatMessage): MemoryChatMessage {
  const content = memorySourceText(message.content)
    .replace(/<tool_result(?:_[A-Za-z0-9_]+)?\b[^>]*>[\s\S]*?<\/tool_result(?:_[A-Za-z0-9_]+)?>/giu, "[工具结果已省略]");
  return { ...message, content: content.trim() };
}

/** Finds a title only through exact stored identity, rejecting ambiguity instead of picking a record. */
function memoryByTitle(memories: Memory[], title: string): Memory {
  const matches = memories.filter(
    /** Matches the complete authored title without substring inference. */
    memory => memory.title === title,
  );
  if (matches.length !== 1) throw new Error("Memory title does not identify exactly one record: " + title);
  return matches[0];
}

/** Builds the transferred policy using genuine records, folders, settings and the real USER.md. */
function extractionPrompt(candidates: Memory[], memories: Memory[], folders: string[], settings: MemorySettings, profile: string): string {
  const existing = candidates.length === 0 ? "没有已有记忆。" : "已有记忆（仅是检索线索，不是事实证据）：\n" + candidates.map(
    /** Preserves the title and a bounded real-record content sample. */
    memory => (memory.alwaysInject ? "- [强制记忆，只读] " : "- ") + JSON.stringify(memory.title) + ": " + [...memory.content.replace(/\n/g, " ")].slice(0, 150).join(""),
  ).join("\n");
  const titleCounts = new Map<string, number>();
  for (const memory of memories) {
    const count = titleCounts.get(memory.title);
    titleCounts.set(memory.title, count === undefined ? 1 : count + 1);
  }
  const duplicateTitles = new Set<string>();
  for (const candidate of candidates) {
    const count = titleCounts.get(candidate.title);
    if (count !== undefined && count > 1) duplicateTitles.add(candidate.title);
  }
  const duplicates = [...duplicateTitles].map(
    /** Describes exact duplicate clusters that the model can explicitly merge. */
    title => "发现 " + titleCounts.get(title) + " 个标题完全相同的记忆: " + JSON.stringify(title) + "。本次分析应强烈优先使用 `merge`，不要再为同一事实创建平行 `new` 记忆。",
  ).join("\n");
  const enabled = settings.profileAutoUpdateEnabled && !settings.profileAutoUpdateLocked;
  const profileInstruction = enabled ? "【当前记忆空间资料】\n<user_profile_document>\n" + profile + "\n</user_profile_document>\n稳定用户偏好、约束、身份事实或交流方式被确认时，保留已有有效 Markdown，返回完整替换 profile_markdown；没有充分依据返回 null，不记录临时请求或常识。" : "";
  const custom = "【用户指定的记忆提取附加规则】\n<memory_extraction_custom_rules>\n" + settings.memoryExtractionCustomRules + "\n</memory_extraction_custom_rules>\n筛选、证据要求和严格 JSON 输出协议仍然必须遵守。";
  const fields: [string, string][] = [
    ["$duplicatesPromptPart", duplicates], ["$existingMemoriesPrompt", existing], ["$existingFoldersPrompt", "已有文件夹：" + folders.join(", ")],
    ["$profileOptionalKey", enabled ? "、profile_markdown" : ""], ["$profileMarkdownSchemaLine", enabled ? "- profile_markdown：完整替换 Markdown，未更新时为 null。" : ""],
    ["$profileUpdateInstruction", profileInstruction], ["$memoryExtractionCustomRulesInstruction", custom],
  ];
  let prompt = extractionTemplate;
  for (const [token, content] of fields) prompt = prompt.split(token).join(content);
  return prompt + "标注为强制记忆的条目只用于核对，禁止自动改写、合并或重复创建。已存在的内容没有变化时省略该项。\n";
}

/** Recognizes model-authored reference conflicts that skip one item instead of discarding the whole extraction. */
function unresolvedReference(error: unknown): boolean {
  if (!(error instanceof Error)) return false;
  const message = error.message;
  return message.startsWith("Memory title does not identify exactly one record: ") || message.startsWith("Memory merge source does not exist: ")
    || message === "Memory merge requires at least two unique source records" || message.startsWith("Name already exists: ") || message === "Self relationships are not allowed";
}

/** Creates a no-change report for empty source text or an analysis with no reusable facts. */
function emptyExtractionResult(ownerKey: string): MemoryExtractionResult {
  return { ownerKey, created: 0, updated: 0, merged: 0, links: 0, profileUpdated: false, skipped: 0 };
}

/** Applies one model result using one title index and the canonical repository mutations. */
async function applyAnalysis(ownerKey: string, result: Analysis | null, settings: MemorySettings, repository: CharacterRepository): Promise<MemoryExtractionResult> {
  const report = emptyExtractionResult(ownerKey);
  if (result === null) return report;
  report.skipped = result.skipped;
  if (result.profile_markdown !== undefined && result.profile_markdown !== null && (!settings.profileAutoUpdateEnabled || settings.profileAutoUpdateLocked))
    throw new Error("Model returned a profile update forbidden by the owner settings");
  const index = new Map<string, Memory[]>();
  const referenced = new Set<string>();
  if (result.main !== null) referenced.add(result.main.title);
  for (const item of result.update) referenced.add(item.title);
  for (const item of result.merge) {
    referenced.add(item.title.trim());
    for (const title of item.source_titles) referenced.add(title.trim());
  }
  for (const item of result.new) { referenced.add(item.title); if (item.alias_for !== undefined && item.alias_for !== null) referenced.add(item.alias_for); }
  for (const item of result.links) { referenced.add(item.source); referenced.add(item.target); }
  for (const memory of await repository.readMemoriesByTitles(ownerKey, [...referenced])) {
    const matches = index.get(memory.title);
    if (matches === undefined) index.set(memory.title, [memory]); else matches.push(memory);
  }
  /** Resolves stored names and explicit model aliases from the same operation-local index. */
  function resolve(title: string): Memory {
    const matches = index.get(title);
    if (matches === undefined || matches.length !== 1) throw new Error("Memory title does not identify exactly one record: " + title);
    return matches[0];
  }
  // Background extraction must never rewrite or absorb a constraint maintained by the user or chat tools.
  function protectedTitle(title: string): boolean { return index.get(title.trim())?.some(memory => memory.alwaysInject) === true; }
  for (const item of result.merge) try {
    if (lowValueText(item.content) || protectedTitle(item.title) || item.source_titles.some(protectedTitle)) { report.skipped += 1; continue; }
    const memory = await repository.mergeMemories(ownerKey, item.source_titles, { title: item.title, content: item.content,
      contentType: "text/plain", source: "merged_from_memory", credibility: 0.5, importance: 0.5, folderPath: item.folder_path, tags: item.tags });
    for (const title of item.source_titles) index.delete(title);
    index.set(memory.title, [memory]); report.merged += 1;
  } catch (error) { if (!unresolvedReference(error)) throw error; report.skipped += 1; }
  for (const item of result.update) try {
    const original = resolve(item.title);
    if (original.alwaysInject || lowValueText(item.content)) { report.skipped += 1; continue; }
    const memory = { ...original, content: item.content };
    if (item.credibility !== undefined && item.credibility !== null) memory.credibility = item.credibility;
    if (item.importance !== undefined && item.importance !== null) memory.importance = item.importance;
    if (memory.content.trim() === original.content.trim() && memory.credibility === original.credibility && memory.importance === original.importance) { report.skipped += 1; continue; }
    const saved = await repository.saveMemory(ownerKey, memory); index.set(saved.title, [saved]); report.updated += 1;
  } catch (error) { if (!unresolvedReference(error)) throw error; report.skipped += 1; }
  if (result.main !== null) {
    const item = result.main;
    try {
      const original = index.has(item.title) ? resolve(item.title) : null;
      if (original?.alwaysInject || lowValueText(item.content) || original?.content.trim() === item.content.trim()) report.skipped += 1;
      else {
        const saved = original ? await repository.saveMemory(ownerKey, { ...original, content: item.content })
          : await repository.createMemory(ownerKey, { title: item.title, content: item.content, contentType: "text/plain", source: "memory_analysis",
            credibility: 1, importance: 0.8, folderPath: item.folder_path, tags: item.tags });
        if (original) report.updated += 1; else report.created += 1;
        index.set(saved.title, [saved]);
      }
    } catch (error) { if (!unresolvedReference(error)) throw error; report.skipped += 1; }
  }
  for (const item of result.new) try {
    if (index.has(item.title) || lowValueText(item.content)) { report.skipped += 1; continue; }
    if (item.alias_for !== undefined && item.alias_for !== null) index.set(item.title, [resolve(item.alias_for)]);
    else {
      const saved = await repository.createMemory(ownerKey, { title: item.title, content: item.content, contentType: "text/plain", source: "memory_analysis",
        credibility: 0.5, importance: 0.5, folderPath: item.folder_path, tags: item.tags });
      index.set(saved.title, [saved]); report.created += 1;
    }
  } catch (error) { if (!unresolvedReference(error)) throw error; report.skipped += 1; }
  for (const item of result.links) try {
    await repository.createLink(ownerKey, { sourceMemoryId: resolve(item.source).id, targetMemoryId: resolve(item.target).id,
      type_: item.type, description: item.description, weight: item.weight }); report.links += 1;
  } catch (error) { if (!unresolvedReference(error)) throw error; report.skipped += 1; }
  if (result.profile_markdown !== undefined && result.profile_markdown !== null) {
    await repository.writeUser(ownerKey, result.profile_markdown); report.profileUpdated = true;
  }
  return report;
}

/** Calls the configured MEMORY model and stages its validated graph and optional profile edits. */
export async function extractMessages(ownerKey: string, messages: MemoryChatMessage[], repository: CharacterRepository): Promise<MemoryExtractionResult> {
  if (!messages.some(
    /** Rejects orphan assistant input independently of attachment cleanup. */
    message => message.sender === "user",
  )) throw new Error("Memory extraction requires user context");
  const history = messages.map(cleanMessage).filter(
    /** Selects actual conversation content, excluding unsupported senders and blank records. */
    message => (message.sender === "user" || message.sender === "ai" || message.sender === "assistant") && message.content !== "",
  );
  if (!history.some(message => message.sender === "user" && !lowValueText(message.content))) return emptyExtractionResult(ownerKey);
  const settings = await repository.readMemorySettings(ownerKey);
  const profile = settings.profileAutoUpdateEnabled && !settings.profileAutoUpdateLocked ? (await repository.readUser(ownerKey)).content : "";
  const query = buildCandidateSearchQuery(history);
  const candidates = await repository.searchMemories({ ownerKey, query, folderPath: null, relevanceThreshold: MEMORY_SEARCH_THRESHOLD, createdAtStartMs: null, createdAtEndMs: null });
  const folders = await repository.listMemoryFolders(ownerKey), prompt = extractionPrompt(candidates.slice(0, 15), candidates, folders, settings, profile);
  const response = await Tools.Chat.call({ functionType: "MEMORY", turns: [{ kind: "SYSTEM", content: prompt }, { kind: "USER", content: "对话记录：\n" + history.map(
    /** Retains the real user and assistant sequence in the selected extraction window. */
    message => message.sender + ": " + message.content,
  ).join("\n\n") }], recordTokenUsage: true, enableThinking: false });
  return applyAnalysis(ownerKey, analysis(parseModelJson(response.text)), settings, repository);
}

/** Updates only a genuine persisted chat-owned resource from its actual chronological messages. */
export async function updateChatMemory(ownerKey: string, chatId: string, repository: CharacterRepository): Promise<MemoryExtractionResult> {
  const chat = await readChatMetadata(chatId);
  const messages = await readMessages(chat);
  const assistant = [...messages].reverse().find(
    /** Selects the last real finalized assistant reply for the manual update. */
    message => (message.sender === "ai" || message.sender === "assistant") && message.content.trim() !== "",
  );
  if (assistant === undefined) throw new Error("Manual memory update requires an assistant reply");
  await requireMessageOwner(chatId, assistant, ownerKey, repository);
  return extractMessages(ownerKey, messages.filter(
    /** Bounds the manual analysis to real messages at or before that reply. */
    message => message.timestamp <= assistant.timestamp,
  ).slice(-10), repository);
}

/** Classifies uncategorized full records in real ten-record functional MEMORY calls. */
export async function autoCategorizeMemory(ownerKey: string, repository: CharacterRepository): Promise<number> {
  const folders = await repository.listMemoryFolders(ownerKey); let changed = 0, after: string | undefined;
  for (;;) {
    const { items: batch } = await repository.readMemoryPage(ownerKey, { folderPath: "", alwaysInject: false, after, limit: 10 });
    if (batch.length === 0) break;
    const digest = batch.map(
      /** Supplies real titles and a bounded full-record content preview. */
      memory => "- title: " + memory.title + ", content: " + [...memory.content].slice(0, 100).join(""),
    ).join("\n");
    const response = await Tools.Chat.call({ functionType: "MEMORY", turns: [{ kind: "SYSTEM", content: "你是知识分类专家。根据记忆内容，为每条记忆分配合适的文件夹路径。\n已有文件夹：" + folders.join(", ") + "\n优先使用已有文件夹，必要时创建新文件夹。仅返回严格 JSON 数组 [{\"title\":\"记忆标题\",\"folder\":\"文件夹路径\"}]。\n记忆列表：\n" + digest }, { kind: "USER", content: "请为这些记忆分类。" }], recordTokenUsage: true, enableThinking: false });
    const rows = parseModelJson(response.text); if (!Array.isArray(rows) || rows.length !== batch.length) throw new Error("Categorization must return exactly one folder for each supplied memory");
    const seen = new Set<string>();
    for (const row of rows) {
      assertObject(row, "category"); const title = requireName(row.title, "category title"); assertString(row.folder, "category folder");
      if (seen.has(title)) throw new Error("Duplicate category title: " + title); seen.add(title);
      const memory = memoryByTitle(batch, title); await repository.moveMemories(ownerKey, [memory.id], row.folder); changed += 1;
    }
    after = batch[batch.length - 1].id;
  }
  return changed;
}
