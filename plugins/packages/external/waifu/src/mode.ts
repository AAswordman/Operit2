import type { Settings } from "./api.js";
import { defaultSettings, identifier, validateSettings } from "./settings.js";
import { text } from "./lang.js";

export interface Mode {
  replyMode: "sentence" | "ai";
  enabled: boolean;
  mergeSend: boolean;
  mergeDelayMs: number;
  settings: Settings;
}
export interface Target { selection: string; name: string }
interface Character { id: string; name: string; avatarUri?: string | null }
export interface ModeEntry extends Target {
  kind: "card" | "group" | "model";
  replyMode: Mode["replyMode"];
  avatarUri?: string | null;
  active: boolean;
  enabled: boolean;
}
export interface ModeContext { target: Target; mode: Mode }
interface ModeStore { bindings: Record<string, Mode> }
type Active = { CharacterCard: { id: string } } | { CharacterGroup: { id: string } } | { Model: { id: "chat" } };
let store: Promise<ModeStore> | null = null;

/** Loads only the independent ordinary-chat mode authoring state. */
function loadModes(): Promise<ModeStore> {
  if (store === null) store = PluginConfig.use<ModeStore>("mode", { bindings: {} }).then(async config => {
    // Existing role settings predate reply selection and always used sentence splitting.
    const legacy = Object.values(config.bindings).filter(mode => mode.replyMode === undefined);
    for (const mode of legacy) mode.replyMode = "sentence";
    if (legacy.length) await PluginConfig.flush(config);
    return config;
  });
  return store;
}

/** Calls the declared character dependency without interpreting its private storage. */
function characters<I, O>(method: string, input: I): Promise<O> {
  return ToolPkg.callDependency<I, O>("com.operit.character_cards", method, input);
}

/** Finds an explicit role selection; conversations created without the character plugin remain unbound. */
export async function chatTarget(chatId: string): Promise<string | null> {
  const binding = await characters<{ chatId: string }, { chatId: string; selection: string } | null>("chat.configuration.binding.find", { chatId: identifier(chatId, "chatId") });
  if (binding === null) return null;
  return identifier(binding.selection, "character selection");
}

/** Reads the same currently active card or group shown by the original Waifu settings page. */
export async function activeTarget(): Promise<Target> {
  const active = await characters<Record<string, never>, Active>("activePrompt.get", {});
  if ("CharacterCard" in active) {
    const card = await characters<{ id: string }, { name: string }>("character.get", active.CharacterCard);
    return { selection: `card:${active.CharacterCard.id}`, name: card.name };
  }
  if ("CharacterGroup" in active) {
    const group = await characters<{ id: string }, { name: string }>("group.get", active.CharacterGroup);
    return { selection: `group:${active.CharacterGroup.id}`, name: group.name };
  }
  if (active.Model.id !== "chat") throw new Error("Invalid active model selection");
  return { selection: "model:chat", name: text("modelChat") };
}

/** Lists available selections without creating settings or activating a role. */
export async function modeEntries(): Promise<ModeEntry[]> {
  const [cards, groups, active, config] = await Promise.all([
    characters<Record<string, never>, Character[]>("character.list", {}),
    characters<Record<string, never>, Character[]>("group.list", {}),
    characters<Record<string, never>, Active>("activePrompt.get", {}),
    loadModes(),
  ]);
  /** Projects only the fields needed by the role picker. */
  function entry(kind: ModeEntry["kind"], item: Character, current: boolean): ModeEntry {
    const selection = `${kind}:${item.id}`;
    const mode = config.bindings[selection];
    return { kind, selection, name: item.name, avatarUri: item.avatarUri, active: current,
      enabled: mode?.enabled === true, replyMode: mode === undefined ? "sentence" : mode.replyMode };
  }
  return [
    ...cards.map(card => entry("card", card, "CharacterCard" in active && active.CharacterCard.id === card.id)),
    ...groups.map(group => entry("group", group, "CharacterGroup" in active && active.CharacterGroup.id === group.id)),
    entry("model", { id: "chat", name: text("modelChat") }, "Model" in active),
  ].sort((a, b) => Number(b.active) - Number(a.active));
}

/** Initializes a new role with the ordinary chat defaults. */
function defaultMode(): Mode {
  return { replyMode: "sentence", enabled: false, mergeSend: false, mergeDelayMs: 5000, settings: defaultSettings() };
}

/** Returns an isolated draft without writing defaults to storage. */
export async function readMode(selection: string): Promise<Mode> {
  const mode = (await loadModes()).bindings[identifier(selection, "selection")];
  return mode === undefined ? defaultMode() : JSON.parse(JSON.stringify(mode)) as Mode;
}

/** Authors a new explicitly selected role binding with the original disabled defaults. */
export async function ensureMode(selection: string): Promise<Mode> {
  identifier(selection, "selection");
  const config = await loadModes();
  if (config.bindings[selection] === undefined) {
    config.bindings[selection] = defaultMode();
    await PluginConfig.flush(config);
  }
  return JSON.parse(JSON.stringify(config.bindings[selection])) as Mode;
}

/** Reads an enabled role mode without creating a binding during ordinary model execution. */
export async function modeForChat(chatId: string): Promise<(Mode & { selection: string }) | null> {
  const selection = await chatTarget(chatId);
  if (selection === null) return null;
  const config = await loadModes();
  const mode = config.bindings[selection];
  if (mode === undefined || !mode.enabled) return null;
  return { ...JSON.parse(JSON.stringify(mode)) as Mode, selection };
}

/** Loads the authoring context used by native settings and CLI controls. */
export async function modeContext(): Promise<ModeContext> {
  const target = await activeTarget();
  return { target, mode: await ensureMode(target.selection) };
}

/** Saves one complete role-bound mode and validates timing before persistence. */
export async function saveMode(selection: string, mode: Mode): Promise<Mode> {
  identifier(selection, "selection");
  if (typeof mode.enabled !== "boolean" || typeof mode.mergeSend !== "boolean") throw new Error("Mode switches must be boolean");
  if (!Number.isSafeInteger(mode.mergeDelayMs) || mode.mergeDelayMs < 500 || mode.mergeDelayMs > 10000) throw new Error("Merge delay must be between 500 and 10000 ms");
  if (mode.replyMode !== "sentence" && mode.replyMode !== "ai") throw new Error("Invalid Waifu reply mode");
  const checked: Mode = { replyMode: mode.replyMode, enabled: mode.enabled, mergeSend: mode.mergeSend, mergeDelayMs: mode.mergeDelayMs, settings: validateSettings(mode.settings) };
  const config = await loadModes();
  config.bindings = { ...config.bindings, [selection]: checked };
  await PluginConfig.flush(config);
  return JSON.parse(JSON.stringify(checked)) as Mode;
}

/** Adds a native input-menu switch for the current conversation's bound role. */
export async function inputMenu(event: ToolPkg.InputMenuToggleHookEvent): Promise<ToolPkg.InputMenuToggleObjectResult | void> {
  const { action, chatId, toggleId } = event.eventPayload;
  if (chatId === undefined || (action !== "create" && action !== "toggle")) return;
  if (action === "toggle" && toggleId !== "waifu.mode") return;
  const selection = await chatTarget(chatId);
  if (selection === null) return;
  const mode = await ensureMode(selection);
  if (action === "toggle") await saveMode(selection, { ...mode, enabled: !mode.enabled });
  else {
    return { toggles: [
      { id: "waifu.mode", title: text("waifuMode"), description: text("menuToggleDescription"), icon: "Face", isChecked: mode.enabled },
    ] };
  }
}
