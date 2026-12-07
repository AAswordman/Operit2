import schema from "./meta-schema.json";
import type { Storage } from "../../../../../types/v201/storage";
import declarations from "./merge.json";
import type { StoragePreferencesMergeDescriptor } from "../../../../../types/v201/storage.generated";
const merge = declarations as Record<keyof typeof declarations, StoragePreferencesMergeDescriptor>;
import { clone } from "./records";
import { finishOperit1Import } from "./operit1-import-repair";
import { CharacterMemoryDatabase } from "./memory";
import { closeMemoryScheduleStore } from "./device-schedule";
import { traceCharacterLoad } from "../diagnostics";

export const configurationNames = ["cards", "groups", "tags", "stores", "conversationGroups"] as const;
export type ConfigurationName = typeof configurationNames[number];
export type ConfigurationSnapshot = Record<ConfigurationName, Storage.Preferences>;
export const recordPrefix = "record_";

/** Reads complete configuration documents from an immutable native preference snapshot. */
export function documents<T>(preferences: Storage.Preferences): T[] {
  return preferences.entries().filter(([key]) => key.startsWith(recordPrefix)).map(([, value]) => clone(value) as T);
}

/** Selects one complete configuration document without a collection adapter or revision counter. */
export function document<T>(preferences: Storage.Preferences, id: string): T | undefined {
  return clone(preferences.get<T>(recordPrefix + id));
}

/** Retains the native preference owners independently of the memory object engine. */
export class CharacterStorage {
  /** Retains explicit storage owners without emulating a cross-engine transaction. */
  private constructor(
    readonly configuration: Record<ConfigurationName, Storage.DataStore>,
    readonly metadata: Storage.DataStore,
    readonly chats: Storage.DataStore,
    readonly memory: CharacterMemoryDatabase,
  ) {}

  /** Opens the real owners for explicit inspection without migrating or initializing business data. */
  static async openForRecovery(): Promise<CharacterStorage> {
    const directory = ToolPkg.getSpaceDataDir();
    if (typeof directory !== "string" || directory.trim() === "") throw new Error("Plugin data directory is unavailable");
    const handles: Storage.DataStore[] = [];
    let memory: CharacterMemoryDatabase | undefined;
    try {
      /** Opens a declared JSON owner through the native preferences interface. */
      async function open(name: keyof typeof merge): Promise<Storage.DataStore> {
        const store = await traceCharacterLoad(1, "storage.open." + name,
          () => Tools.Storage.dataStore.open({ path: directory + "/" + name + ".preferences.json", merge: merge[name] }));
        handles.push(store);
        return store;
      }
      const configuration = {} as Record<ConfigurationName, Storage.DataStore>;
      for (const name of configurationNames) configuration[name] = await open(name);
      const metadata = await open("meta"), chats = await open("chats");
      memory = await traceCharacterLoad(1, "storage.open.memory", () => CharacterMemoryDatabase.open());
      return new CharacterStorage(configuration, metadata, chats, memory);
    } catch (error) {
      const closed = await traceCharacterLoad(1, "storage.open.cleanup",
        () => Promise.allSettled([...handles.map(handle => handle.close()), ...(memory === undefined ? [] : [memory.close()])]));
      const failures = closed.filter((result): result is PromiseRejectedResult => result.status === "rejected").map(result => result.reason);
      if (failures.length !== 0) throw Object.assign(new Error("Character storage open and handle cleanup failed"), { cause: error, cleanupErrors: failures });
      throw error;
    }
  }

  /** Opens current storage without scanning or converting imported memory libraries. */
  static async open(): Promise<CharacterStorage> {
    const storage = await CharacterStorage.openForRecovery();
    try {
      storage.metadata.withSchema(schema.version, schema.steps as Storage.MigrationRule[][]);
      await traceCharacterLoad(1, "storage.metadata.migrate", () => storage.metadata.data());
      await traceCharacterLoad(1, "storage.import.complete", () => finishOperit1Import(storage));
      return storage;
    } catch (error) {
      try { await traceCharacterLoad(1, "storage.close", () => storage.close()); }
      catch (cleanupError) { throw Object.assign(new Error("Character storage open and handle cleanup failed"), { cause: error, cleanupError }); }
      throw error;
    }
  }

  /** Reads each configuration owner's immutable snapshot without loading memory objects. */
  async data(): Promise<ConfigurationSnapshot> {
    const result = {} as ConfigurationSnapshot;
    for (const name of configurationNames) result[name] = await this.configuration[name].data();
    return result;
  }

  /** Releases every retained host handle after an unsuccessful repository initialization. */
  async close(): Promise<void> {
    const closed = await Promise.allSettled([
      ...Object.values(this.configuration).map(handle => handle.close()),
      this.metadata.close(), this.chats.close(), this.memory.close(),
      closeMemoryScheduleStore(),
    ]);
    const failures = closed.filter((result): result is PromiseRejectedResult => result.status === "rejected").map(result => result.reason);
    if (failures.length !== 0) throw Object.assign(new Error("Character storage handle cleanup failed"), { cleanupErrors: failures });
  }
}
