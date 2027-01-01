import type { CharacterRepository } from "./canonical";
import { parseChatSelection } from "./chat-bindings";
import type { DomainOperation } from "./api";

/** Captures only plugin-owned references; independent configuration values remain with their actual owners. */
export interface SelectionReferences {
  readonly selection: string;
  readonly themeConfigId: string | null;
  readonly ttsConfigId: string | null;
}

/** Defines one private picker row, not an independent Theme SDK record or a persisted role-owned theme. */
export interface ThemeChoice { readonly id: string; readonly label: string }

/** Describes local application dependencies, not a new SDK DTO, host registration or storage framework. */
export interface IndependentConfigurationAccess {
  /** Projects actual independent theme records into ephemeral picker labels without storing their values in roles. */
  readThemeChoices(): Promise<ThemeChoice[]>;
  /** Resolves only after the real theme owner has confirmed applying this exact config. */
  applyTheme(id: string): Promise<void>;
  /** Resolves only after the real speech owner has confirmed applying this exact config. */
  applyTts(id: string): Promise<void>;
}

interface SelectionCommit<T> {
  readonly references: SelectionReferences;
  readonly value: T;
}

/** Serializes role changes and their optional settings in selection order. */
export interface SelectionApplication {
  commit<T>(save: () => Promise<SelectionCommit<T>>): Promise<T>;
}

/** Reads only the selected actor's own settings. */
export async function readSelectionReferences(
  repository: Pick<CharacterRepository, "getCharacter" | "getGroup">,
  selection: string,
): Promise<SelectionReferences> {
  const actor = parseChatSelection(selection);
  switch (actor.kind) {
    case "model":
      return { selection, themeConfigId: null, ttsConfigId: null };
    case "card": {
      const { themeConfigId, ttsConfigId } = await repository.getCharacter(actor.id);
      return { selection, themeConfigId, ttsConfigId };
    }
    case "group": {
      const { themeConfigId } = await repository.getGroup(actor.id);
      return { selection, themeConfigId, ttsConfigId: null };
    }
  }
}

/** Applies independent preferences after the role has been saved. */
async function applyConfigurations(
  { selection, themeConfigId, ttsConfigId }: SelectionReferences,
  access: IndependentConfigurationAccess,
): Promise<void> {
  if (themeConfigId !== null) {
    try {
      await access.applyTheme(themeConfigId);
    } catch (error) {
      console.warn(`[character_cards] ${selection} theme ${themeConfigId} failed`, error);
    }
  }
  if (ttsConfigId !== null) {
    try {
      await access.applyTts(ttsConfigId);
    } catch (error) {
      console.warn(`[character_cards] ${selection} TTS ${ttsConfigId} failed`, error);
    }
  }
}

/** Keeps a delayed configuration write from overtaking a later selection. */
export function createSelectionApplication(access: IndependentConfigurationAccess): SelectionApplication {
  let pending = Promise.resolve();
  return {
    /** Propagates storage errors to the caller while releasing the next operation. */
    async commit<T>(save: () => Promise<SelectionCommit<T>>): Promise<T> {
      const previous = pending;
      let release!: () => void;
      pending = new Promise<void>(resolve => { release = resolve; });
      await previous;
      try {
        const { references, value } = await save();
        await applyConfigurations(references, access);
        return value;
      } finally {
        release();
      }
    },
  };
}

/** Identifies the operations that activate an actor or select one in the chat picker. */
export function isSelectionOperation(operation: DomainOperation): boolean {
  switch (operation) {
    case "character.setActive":
    case "group.setActive":
    case "activePrompt.setModel":
    case "activePrompt.setCard":
    case "activePrompt.setGroup":
    case "activePrompt.activateForChat":
    case "chat.configuration.binding.write":
      return true;
    default:
      return false;
  }
}
