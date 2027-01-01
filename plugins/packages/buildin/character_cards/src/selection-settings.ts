import type { IndependentConfigurationAccess, ThemeChoice } from "./selection-application";
import type { Theme } from "../../../../types/v201/theme";
import type { Tts } from "../../../../types/v201/tts";

let configured: IndependentConfigurationAccess | null = null;

/** Connects only actual independent owners; registration stores callbacks without reading preferences or applying configs. */
export function connectIndependentConfigurations(access: IndependentConfigurationAccess): void {
  if (configured !== null) throw new Error("Independent configuration access has already been connected");
  configured = access;
}

/** Rejects an absent dependency instead of declaring a referenced independent config valid or successfully applied. */
function requiredAccess(): IndependentConfigurationAccess {
  if (configured === null) throw new Error("Independent Theme/TTS configuration capabilities have not been connected");
  return configured;
}

/** Delegates to the one actually connected owner; explicit null plans never request these capabilities. */
export const independentConfigurations: IndependentConfigurationAccess = {
  /** Requires an actual theme directory reader; a missing source cannot become an empty successful chooser. */
  readThemeChoices: () => requiredAccess().readThemeChoices(),
  /** Awaits the actual theme owner's acknowledgement without synthesizing a receipt. */
  applyTheme: id => requiredAccess().applyTheme(id),
  /** Awaits the actual speech owner's acknowledgement without applying a different config on rejection. */
  applyTts: id => requiredAccess().applyTts(id),
};

/** Uses only the authoritative Theme and Tts methods; this plugin does not declare another wire schema. */
type ConfigurationSettings = { Theme: typeof Theme; Tts: typeof Tts };

/** Uses the typed settings SDK directly for picker reads and preference writes. */
export function createSettingsConfigurationAccess(readSettings: () => ConfigurationSettings): IndependentConfigurationAccess {
  return {
    /** Loads the directory only when displaying the theme picker. */
    async readThemeChoices(): Promise<ThemeChoice[]> {
      const { configs } = await readSettings().Theme.listConfigs();
      return configs.map(({ id, name }) => ({ id, label: name }));
    },
    /** Applies the selected theme. */
    async applyTheme(id: string): Promise<void> {
      await readSettings().Theme.applyConfig(id);
    },
    /** Sets the selected voice configuration. */
    async applyTts(id: string): Promise<void> {
      await readSettings().Tts.setCurrentConfigId(id);
    },
  };
}

/** Connects the real domain configuration adapter exactly once during bootstrap without reading directories, opening files or applying prefs. */
export function registerSelectionSettingsAccess(): void {
  connectIndependentConfigurations(createSettingsConfigurationAccess(
    /** Resolves the canonical Theme and Tts capabilities only when a real directory read or application is requested. */
    () => ({ Theme: Tools.Theme, Tts: Tools.Tts }),
  ));
}
