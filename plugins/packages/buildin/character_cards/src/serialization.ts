import { readCharacter } from "./drafts";
import type { Card, Group, Tag, TagChanges, TagValues } from "./model";
import { createCharacterDraft } from "./drafts";
import {
  assertGroup, assertObject, assertString,
  assertStrings, assertTagValues, normalizeNames, requireId, requireName,
} from "./validation";

/** How an imported prompt tag relates to the tags already present on this device. */
export type ImportTagMatchKind =
  | "id"                  /** Same id: reused silently. */
  | "name-and-content"    /** Same name AND content but a different id: needs a decision. */
  | "name-only"           /** Same name only: needs a decision. */
  | "content-only"        /** Same content only: needs a decision. */
  | "none";               /** No local match at all: create a new tag or drop the binding. */

/** One imported tag binding paired with its best local match, awaiting the user's decision. */
export interface ImportTagMatch {
  /** Stable key for the dialog row and the chosen resolution. */
  key: string;
  /** Tag values carried by the imported card. */
  values: TagValues;
  /** Id stored in the imported card (may differ from the local match). */
  sourceId: string;
  /** Classification of the local match. */
  kind: ImportTagMatchKind;
  /** The local tag that matched, or null when there is no match. */
  matched: Tag | null;
  /** Subset of the matched fields, for explaining the decision to the user. */
  matchedBy: ("name" | "content")[];
  /** Whether real field values were carried; an id-only legacy binding cannot be recreated. */
  hasValues: boolean;
}

/** The user's choice for one imported tag binding. */
export type TagImportResolution =
  | { key: string; action: "reuse"; matchedId: string }
  | { key: string; action: "create" }
  | { key: string; action: "drop" };

/** A parsed card plus the tag decisions the user must confirm before import. */
export interface CharacterImportAnalysis {
  format: "operit" | "tavern";
  card: Card;
  matches: ImportTagMatch[];
}

/** Full tag records embedded in an Operit export so tags travel with the card. */
interface ExportedTagRecord extends TagValues {
  id: string;
}
interface TavernData {
  name: string; description: string; personality: string; first_mes: string; avatar: string;
  mes_example: string; scenario: string; creator_notes: string; system_prompt: string;
  post_history_instructions: string; alternate_greetings: string[]; tags: string[];
  creator: string; character_version: string; extensions: Record<string, unknown> | null;
  character_book: Record<string, unknown> | null;
}

/** Applies the Rust TavernCharacterData serde schema's declared initial values. */
function decodeTavernData(value: unknown): TavernData {
  assertObject(value, "酒馆角色数据");
  const data = {
    name: "", description: "", personality: "", first_mes: "", avatar: "", mes_example: "",
    scenario: "", creator_notes: "", system_prompt: "", post_history_instructions: "",
    alternate_greetings: [], tags: [], creator: "", character_version: "",
    extensions: null, character_book: null, ...value,
  };
  for (const field of ["name", "description", "personality", "first_mes", "avatar", "mes_example", "scenario", "creator_notes", "system_prompt", "post_history_instructions", "creator", "character_version"] as const) assertString(data[field], `data.${field}`);
  assertStrings(data.alternate_greetings, "备用开场白");
  assertStrings(data.tags, "酒馆标签");
  if (data.extensions !== null) assertObject(data.extensions, "酒馆扩展");
  if (data.character_book !== null) assertObject(data.character_book, "酒馆世界书");
  return data as TavernData;
}

/** Renders the same trimmed labeled prompt block as the canonical Tavern conversion. */
function labeledBlock(label: string, value: string): string {
  const content = value.trim();
  return content === "" ? "" : `${label}\n${content}`;
}

/** Joins authored prompt blocks without adding separators for intentionally empty fields. */
function joinBlocks(values: string[]): string {
  const parts: string[] = [];
  for (const value of values) if (value.trim() !== "") parts.push(value.trim());
  return parts.join("\n\n");
}

/** Normalizes a name for identity-independent comparison. */
function sameTagIdentity(left: string, right: string): boolean {
  return left.trim().toLocaleLowerCase() === right.trim().toLocaleLowerCase();
}

/** Finds a canonical tag by id without throwing. */
function findTagById(tags: Tag[], id: string): Tag | null {
  for (const tag of tags) if (tag.id === id) return tag;
  return null;
}

/** Reads prompt content from a tag-like value after validating its shape. */
function valuesOf(value: TagValues): TagValues {
  assertTagValues(value);
  return { name: value.name, description: value.description, promptContent: value.promptContent, tagType: value.tagType };
}

/**
 * Classifies one imported tag against the local tag library. An exact id match is
 * reused without asking. Otherwise the same name AND content is preferred, then
 * a same name, then the same content; each of those needs a user decision.
 */
function classifyTag(values: TagValues, sourceId: string, key: string, hasValues: boolean, tags: Tag[]): ImportTagMatch {
  const byId = findTagById(tags, sourceId);
  if (byId !== null) {
    return { key, values, sourceId, kind: "id", matched: byId, matchedBy: ["name", "content"], hasValues };
  }
  const prompt = values.promptContent.trim();
  const name = values.name.trim();
  for (const tag of tags) {
    if (name !== "" && sameTagIdentity(tag.name, name) && tag.promptContent.trim() === prompt) {
      return { key, values, sourceId, kind: "name-and-content", matched: tag, matchedBy: ["name", "content"], hasValues };
    }
  }
  for (const tag of tags) {
    if (name !== "" && sameTagIdentity(tag.name, name)) {
      return { key, values, sourceId, kind: "name-only", matched: tag, matchedBy: ["name"], hasValues };
    }
  }
  for (const tag of tags) {
    if (prompt !== "" && tag.promptContent.trim() === prompt) {
      return { key, values, sourceId, kind: "content-only", matched: tag, matchedBy: ["content"], hasValues };
    }
  }
  return { key, values, sourceId, kind: "none", matched: null, matchedBy: [], hasValues };
}

/** Collects the tag values an imported card binds, keyed by their exported id. */
interface ImportedBinding { sourceId: string; values: TagValues; hasValues: boolean }

/** Reads tag records embedded in an Operit bundle without mutating the parsed document. */
function decodeEmbeddedTags(value: unknown): ExportedTagRecord[] {
  assertObject(value, "角色卡标签集");
  if (!Array.isArray(value.tags)) throw new Error("角色卡标签集格式无效");
  const records: ExportedTagRecord[] = [];
  for (const item of value.tags) {
    assertObject(item, "内嵌标签");
    const record = { id: "", name: "", description: "", promptContent: "", tagType: "CUSTOM", ...item } as ExportedTagRecord;
    assertTagValues(record);
    requireId(record.id, "内嵌标签标识");
    if (record.promptContent.trim() === "" && record.name.trim() === "") continue;
    records.push(record);
  }
  return records;
}

/** Resolves exported tag values for a card's attached ids from an embedded or extension tag list. */
function bindingsForIds(ids: string[], records: ExportedTagRecord[]): ImportedBinding[] {
  const byId = new Map<string, ExportedTagRecord>();
  for (const record of records) byId.set(record.id, record);
  const found: ImportedBinding[] = [];
  const seen = new Set<string>();
  for (const id of ids) {
    requireId(id, "角色标签标识");
    if (seen.has(id)) continue;
    seen.add(id);
    const record = byId.get(id);
    if (record !== undefined) found.push({ sourceId: id, values: valuesOf(record), hasValues: true });
  }
  return found;
}

/** Converts standard Tavern fields using the canonical Chinese prompt and provenance labels. */
function convertStandardTavern(data: TavernData, spec: string, version: string): Card {
  const card = createCharacterDraft();
  card.name = data.name;
  if (data.tags.length !== 0) card.description = `标签：${data.tags.slice(0, 5).join(", ")}${data.tags.length > 5 ? `等${data.tags.length}` : ""}`;
  card.characterSetting = joinBlocks([
    labeledBlock("角色描述：", data.description), labeledBlock("性格特征：", data.personality), labeledBlock("场景设定：", data.scenario),
  ]);
  let greetings = "";
  if (data.alternate_greetings.length !== 0) {
    greetings = "备用问候语：\n";
    for (let index = 0; index < data.alternate_greetings.length; index += 1) greetings += `${index + 1}. ${data.alternate_greetings[index]}\n`;
  }
  card.otherContentChat = joinBlocks([
    labeledBlock("对话示例：", data.mes_example), labeledBlock("系统提示词：", data.system_prompt),
    labeledBlock("历史指令：", data.post_history_instructions), greetings,
  ]);
  if (data.extensions !== null) {
    const extensions: Record<string, unknown> = { depth_prompt: null, ...data.extensions };
    if (extensions.depth_prompt !== null) {
      assertObject(extensions.depth_prompt, "深度提示词");
      const depth = { prompt: "", ...extensions.depth_prompt };
      assertString(depth.prompt, "深度提示词内容");
      card.advancedCustomPrompt = labeledBlock("深度提示词：", depth.prompt);
    }
  }
  card.openingStatement = data.first_mes;
  if (data.avatar.trim() !== "") card.avatarUri = data.avatar;
  let marks = "来源：酒馆角色卡\n";
  if (data.creator.trim() !== "") marks += `作者：${data.creator}\n`;
  if (data.creator_notes.trim() !== "") marks += `作者备注：\n\n${data.creator_notes}\n\n`;
  if (data.character_version.trim() !== "") marks += `版本：${data.character_version}\n`;
  if (data.tags.length !== 0) marks += `原始标签：${data.tags.join(", ")}\n`;
  if (spec.trim() !== "") marks += `格式：${spec}${version.trim() !== "" ? ` v${version}` : ""}\n`;
  card.marks = marks.trim();
  return card;
}

/** Schema marker for an Operit bundle that carries its card and full tag records together. */
const OPERIT_BUNDLE_SCHEMA = "operit_character_bundle_v1";

/** Reads a world-book entry into one generated FUNCTION tag, or null when there is no content. */
function readWorldBookTag(data: TavernData): TagValues | null {
  if (data.character_book === null) return null;
  const book: Record<string, unknown> = { entries: [], ...data.character_book };
  if (!Array.isArray(book.entries)) throw new Error("世界书 entries 必须是数组");
  const parts: string[] = [];
  for (const value of book.entries) {
    assertObject(value, "世界书条目");
    const entry = { name: "", content: "", ...value };
    assertString(entry.name, "世界书条目名称"); assertString(entry.content, "世界书条目内容");
    if (entry.content.trim() !== "") parts.push(`[${entry.name}]\n${entry.content}`);
  }
  const content = parts.join("\n\n").trim();
  if (content === "") return null;
  return { name: `世界书: ${data.name}`, description: `为角色'${data.name}'自动生成的世界书。`, promptContent: content, tagType: "FUNCTION" };
}

/**
 * Parses the selected interchange format into a card plus its declared tag bindings
 * and classifies every binding against the local tag library. This phase never
 * mutates configuration; the user confirms each match before commitCharacterImport.
 */
export function analyzeCharacterImport(content: string, format: "operit" | "tavern", tags: Tag[]): CharacterImportAnalysis {
  assertString(content, "角色卡导入内容");
  const document: unknown = JSON.parse(content);
  let card: Card;
  let bindings: ImportedBinding[] = [];

  if (format === "operit") {
    const isBundle = document !== null && typeof document === "object" && !Array.isArray(document)
      && (document as Record<string, unknown>).schema === OPERIT_BUNDLE_SCHEMA;
    if (isBundle) {
      const bundle = document as Record<string, unknown>;
      assertObject(bundle.card, "角色卡");
      const embeddedTags = decodeEmbeddedTags({ tags: bundle.tags });
      card = readCharacter(bundle.card);
      bindings = bindingsForIds(card.attachedTagIds, embeddedTags);
    } else {
      card = readCharacter(document);
      // A legacy card carried only ids and no values; without values there is
      // nothing to compare by name/content, so it becomes a silent drop.
      bindings = card.attachedTagIds.map(id => {
        requireId(id, "角色标签标识");
        return {
          sourceId: id,
          values: { name: id, description: "", promptContent: "", tagType: "CUSTOM" as const },
          hasValues: false,
        };
      });
    }
  } else if (format === "tavern") {
    assertObject(document, "酒馆角色卡");
    const envelope: Record<string, unknown> = { spec: "", spec_version: "", ...document };
    assertString(envelope.spec, "酒馆 spec"); assertString(envelope.spec_version, "酒馆 spec_version");
    const data = decodeTavernData(envelope.data);
    requireName(data.name, "角色卡名称");
    if (data.extensions !== null && Object.prototype.hasOwnProperty.call(data.extensions, "operit") && data.extensions.operit !== null) {
      const value = data.extensions.operit;
      assertObject(value, "Operit 酒馆扩展");
      const extension: Record<string, unknown> = { schema: "operit_character_card_v1", ...value };
      assertString(extension.schema, "Operit 扩展 schema");
      assertObject(extension.character_card, "Operit 扩展角色卡");
      const payload: Record<string, unknown> = { ...createCharacterDraft(), attachedTags: [], ...extension.character_card };
      assertStrings(payload.attachedTagIds, "扩展角色标签标识");
      if (!Array.isArray(payload.attachedTags)) throw new Error("扩展角色标签必须是数组");
      const records: ExportedTagRecord[] = [];
      for (const value of payload.attachedTags) {
        assertObject(value, "扩展标签");
        const tag = { id: "", name: "", description: "", promptContent: "", tagType: "CUSTOM", ...value } as ExportedTagRecord;
        assertTagValues(tag);
        requireId(tag.id, "扩展标签标识");
        if (tag.promptContent.trim() === "" && tag.name.trim() === "") continue;
        records.push(tag);
      }
      const imported = { ...payload, id: "", createdAt: 0, updatedAt: 0, attachedTagIds: [] };
      card = readCharacter(imported);
      bindings = bindingsForIds(payload.attachedTagIds, records);
    } else {
      card = convertStandardTavern(data, envelope.spec, envelope.spec_version);
    }
    const world = readWorldBookTag(data);
    if (world !== null) bindings.push({ sourceId: "worldbook:" + data.name, values: world, hasValues: true });
  } else throw new Error("角色卡导入格式无效");

  card = { ...card, id: "", createdAt: 0, updatedAt: 0 };
  const matches: ImportTagMatch[] = [];
  for (let index = 0; index < bindings.length; index += 1) {
    const binding = bindings[index];
    matches.push(classifyTag(binding.values, binding.sourceId, "tag-" + index, binding.hasValues, tags));
  }
  return { format, card, matches };
}

/** Applies confirmed tag decisions and returns the card plus staged tag mutations for one import. */
export function applyImportResolutions(
  analysis: CharacterImportAnalysis,
  resolutions: TagImportResolution[],
): { card: Card; tagChanges: TagChanges } {
  const byKey = new Map<string, TagImportResolution>();
  for (const resolution of resolutions) {
    if (byKey.has(resolution.key)) throw new Error("标签导入决策重复");
    byKey.set(resolution.key, resolution);
  }
  const tagChanges: TagChanges = { created: [], updated: [], deleted: [] };
  const attachedIds: string[] = [];
  for (const match of analysis.matches) {
    const resolution = byKey.get(match.key);
    if (resolution === undefined) throw new Error("缺少标签导入决策：" + match.key);
    if (resolution.action === "drop") continue;
    if (resolution.action === "reuse") {
      if (match.matched === null || match.matched.id !== resolution.matchedId)
        throw new Error("绑定的本地标签不存在：" + resolution.matchedId);
      attachedIds.push(resolution.matchedId);
      continue;
    }
    const draftId = `import-tag:${tagChanges.created.length}`;
    tagChanges.created.push({ draftId, values: valuesOf(match.values) });
    attachedIds.push(draftId);
  }
  const card = { ...analysis.card, id: "", createdAt: 0, updatedAt: 0, attachedTagIds: normalizeNames(attachedIds) };
  return { card, tagChanges };
}

/**
 * Programmatic one-step import used by the domain API (no UI to confirm).
 * Reuses exact-id and same-name-and-content tags, creates a tag for other
 * valued bindings, and drops id-only bindings that no longer exist locally.
 */
export function decodeCharacterImport(content: string, format: "operit" | "tavern", tags: Tag[]): { card: Card; tagChanges: TagChanges } {
  const analysis = analyzeCharacterImport(content, format, tags);
  const resolutions: TagImportResolution[] = analysis.matches.map(match => {
    if (match.kind === "id" || match.kind === "name-and-content") {
      return { key: match.key, action: "reuse", matchedId: match.matched!.id };
    }
    if (match.kind === "none" && !match.hasValues) return { key: match.key, action: "drop" };
    return { key: match.key, action: "create" };
  });
  return applyImportResolutions(analysis, resolutions);
}

/** Exports all character fields and attached tag content in the explicitly selected format. */
export function encodeCharacterExport(card: Card, format: "operit" | "tavern", tags: Tag[]): string {
  if (format === "operit") {
    // Embed the full tag records so the card and its tags travel together.
    // The importer still accepts a bare card from older exports.
    const records: ExportedTagRecord[] = [];
    for (const id of card.attachedTagIds) {
      const tag = findTagById(tags, id);
      if (tag === null) continue;
      records.push({ id: tag.id, name: tag.name, description: tag.description, promptContent: tag.promptContent, tagType: tag.tagType });
    }
    return JSON.stringify({ schema: OPERIT_BUNDLE_SCHEMA, card, tags: records }, null, 2);
  }
  if (format !== "tavern") throw new Error("角色卡导出格式无效");
  const attachedTags: { id: string; name: string; description: string; promptContent: string; tagType: string }[] = [];
  const tagNames: string[] = [];
  for (const id of card.attachedTagIds) {
    const tag = findTagById(tags, id);
    if (tag === null) continue;
    attachedTags.push({ id: tag.id, name: tag.name, description: tag.description, promptContent: tag.promptContent, tagType: tag.tagType });
    tagNames.push(tag.name);
  }
  const avatar = card.avatarUri === null ? "" : card.avatarUri;
  const document = {
    spec: "chara_card_v2", spec_version: "2.0",
    data: {
      name: card.name, description: card.description, personality: "", first_mes: card.openingStatement,
      avatar, mes_example: card.otherContentChat, scenario: "", creator_notes: card.marks,
      system_prompt: card.characterSetting, post_history_instructions: card.advancedCustomPrompt,
      alternate_greetings: [], tags: tagNames, creator: "", character_version: "", character_book: null,
      extensions: {
        chub: null, depth_prompt: null,
        operit: {
          schema: "operit_character_card_v1",
          character_card: {
            name: card.name, description: card.description, characterSetting: card.characterSetting,
            openingStatement: card.openingStatement, otherContent: card.otherContentChat,
            otherContentChat: card.otherContentChat, otherContentVoice: card.otherContentVoice,
            avatarUri: card.avatarUri, attachedTagIds: [...card.attachedTagIds], attachedTags,
            advancedCustomPrompt: card.advancedCustomPrompt, marks: card.marks,
            chatModelBindingMode: card.chatModelBindingMode, chatModelId: card.chatModelId, chatProviderId: card.chatProviderId,
            ttsConfigId: card.ttsConfigId, themeConfigId: card.themeConfigId, memoryBindingMode: card.memoryBindingMode,
            sharedMemoryId: card.sharedMemoryId, sharedMemoryMounts: card.sharedMemoryMounts,
            toolAccessConfig: card.toolAccessConfig,
          },
        },
      },
    },
  };
  return JSON.stringify(document, null, 2);
}

/** Imports one complete canonical group record while treating its identity as a new group. */
export function decodeGroupImport(content: string): Group {
  assertString(content, "群组导入内容");
  const document: unknown = JSON.parse(content);
  assertGroup(document);
  return { ...document, id: "", createdAt: 0, updatedAt: 0 };
}
