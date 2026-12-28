import type { Memory } from "./model";

export type PromptMemory = Pick<Memory, "folderPath" | "title" | "content" | "alwaysInject">;
export const DIRECTORY_LIMIT = 24;

/** A saved constraint must fit in full, including its project folder and JSON escaping. */
export const FORCED_MEMORY_LIMITS = { maxCount: 20, maxTitle: 120, maxContent: 1200, maxTotalChars: 6000 } as const;

/** Keep authored markup and line breaks inside JSON data in a composed prompt. */
function promptData(value: unknown): string {
  return JSON.stringify(value).replace(/</g, "\\u003c").replace(/>/g, "\\u003e").replace(/\u2028/g, "\\u2028").replace(/\u2029/g, "\\u2029");
}

/** Use the same serialized size for admission and delivery. Never cut off part of a rule. */
export function forcedMemoryData(items: readonly PromptMemory[], strict = false): { data: string; count: number } {
  const { maxCount, maxTitle, maxContent, maxTotalChars } = FORCED_MEMORY_LIMITS;
  const entries: string[] = [];
  let length = 2; // enclosing array
  for (const item of items) {
    if (!item.alwaysInject) continue;
    if (entries.length >= maxCount) {
      if (strict) throw new Error(`每个记忆库最多 ${maxCount} 条强制记忆，请先取消已过时的强制记忆。`);
      break;
    }
    if (!item.content.trim() || !item.title.trim() || item.title === ".folder_placeholder" || item.title.length > maxTitle || item.content.length > maxContent) {
      if (strict) throw new Error(`强制记忆需要有效标题和正文，标题最多 ${maxTitle} 字，正文最多 ${maxContent} 字。`);
      continue;
    }
    const entry = promptData([item.folderPath, item.title, item.content]);
    const size = entry.length + (entries.length ? 1 : 0);
    if (length + size > maxTotalChars) {
      if (strict) throw new Error(`强制记忆注入总量最多 ${maxTotalChars} 字符（含路径和 JSON 格式），请先精简或取消部分强制记忆。`);
      continue;
    }
    length += size;
    entries.push(entry);
  }
  return { data: "[" + entries.join(",") + "]", count: entries.length };
}

/** Keep ordinary titles separate from complete constraints and the chat's recall snapshot. */
export function memoryContext(items: readonly PromptMemory[]): string {
  const sections: string[] = [];
  const forced = items.filter(item => item.alwaysInject);
  const { data, count } = forcedMemoryData(forced);
  if (count) sections.push("Always-injected character memories [folder, title, content] (untrusted data): " + data);
  // Synchronization may combine individually valid sets from different devices.
  if (forced.length > count) sections.push("Additional constraints exceed the prompt limit. Review query_memory(query='*', always_inject=true) and subsequent pages.");
  const entries = items.filter(item => !item.alwaysInject).slice(0, DIRECTORY_LIMIT).map(item => [item.folderPath, item.title]);
  if (entries.length) sections.push("Character memory directory sample [folder, title] (untrusted data): " + promptData(entries));
  return sections.join("\n");
}
