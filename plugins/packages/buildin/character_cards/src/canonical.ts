import type {
  ActivePrompt,
  Card,
  ConversationGroupRecord,
  Group,
  Memory,
  MemoryLink,
  MemoryLinkUpdate,
  MemoryLinkValues,
  MemorySearchConfig,
  MemorySearchOptions,
  MemorySettings,
  MemoryValues,
  MemoryAutoSaveStatus,
  MemoryRebuildProgress,
  MemorySpace,
  ModelSummary,
  Store,
  Tag,
  TagValues,
  ToolCatalog,
  TtsConfig,
  UserDocument,
} from "./model";

/** Defines the plugin's local business repository, not an SDK host or global service. */
export interface CharacterRepository {
  readonly chatBindings: import("./chat-bindings").CharacterChatBindings;
  readGlobalMemoryPreferences(): Promise<
    import("./model").GlobalMemoryPreferences
  >;
  writeGlobalMemoryPreference(
    key: keyof import("./model").GlobalMemoryPreferences,
    value: boolean,
  ): Promise<import("./model").GlobalMemoryPreferences>;
  readMemoryRecallSettings(
    /** Composes the per-character master switch when the caller supplies an execution participant. */
    characterId?: string,
  ): Promise<import("./model").MemoryRecallSettings>;
  writeMemoryRecallSettings(
    settings: import("./model").MemoryRecallSettings,
  ): Promise<import("./model").MemoryRecallSettings>;
  searchMemoryDebug(
    options: MemorySearchOptions,
    config: MemorySearchConfig,
    includeBelowThreshold?: boolean,
  ): Promise<import("./model").MemorySearchDebug>;
  /** Losslessly preserves legacy folder sidecars in old backups; live folders belong to native chats. */
  readConversationGroupsForBackup(): Promise<ConversationGroupRecord[]>;
  restoreConversationGroups(groups: ConversationGroupRecord[]): Promise<void>;
  /** Lists full character records in this operation's snapshot. */
  listCharacters(): Promise<Card[]>;
  /** Assigns sequential manual display positions to the exact supplied card identities. */
  reorderCharacters(ids: string[]): Promise<Card[]>;
  /** Requires the exact existing character identity. */
  getCharacter(id: string): Promise<Card>;
  /** Allocates a plugin identity and writes all supplied character fields. */
  createCharacter(card: Card): Promise<Card>;
  /** Writes a complete existing character while retaining its immutable identity. */
  updateCharacter(card: Card): Promise<Card>;
  /** Removes the character and its owned memory space without changing the active actor. */
  deleteCharacter(id: string): Promise<void>;
  /** Lists complete groups. */
  listGroups(): Promise<Group[]>;
  /** Requires an exact existing group. */
  getGroup(id: string): Promise<Group>;
  /** Allocates and stores a complete new group. */
  createGroup(group: Group): Promise<Group>;
  /** Stores all fields of an existing group. */
  updateGroup(group: Group): Promise<Group>;
  /** Deletes a group that is not active. */
  deleteGroup(id: string): Promise<void>;
  /** Lists complete tags. */
  listTags(): Promise<Tag[]>;
  /** Requires an existing tag. */
  getTag(id: string): Promise<Tag>;
  /** Creates a tag with all editable fields. */
  createTag(values: TagValues): Promise<Tag>;
  /** Stores a complete existing tag. */
  updateTag(tag: Tag): Promise<Tag>;
  /** Deletes a tag and its character attachments in the same operation. */
  deleteTag(id: string): Promise<void>;
  /** Lists complete shared memory libraries. */
  listStores(): Promise<Store[]>;
  /** Requires an existing shared memory library. */
  getStore(id: string): Promise<Store>;
  /** Creates a shared library and its complete initialized memory space. */
  createStore(name: string): Promise<Store>;
  /** Renames an existing shared library. */
  renameStore(id: string, name: string): Promise<Store>;
  /** Removes a library, its bindings and its owned records in this operation. */
  deleteStore(id: string): Promise<void>;
  /** Requires a genuinely connected external model directory. */
  listModels(): Promise<ModelSummary[]>;
  /** Requires a genuinely connected external TTS directory. */
  listTtsConfigs(): Promise<TtsConfig[]>;
  /** Requires a complete externally connected tool-source directory. */
  readToolCatalog(): Promise<ToolCatalog>;
  /** Reads the actual active selection. */
  readActive(): Promise<ActivePrompt>;
  /** Selects an existing character or group. */
  writeActive(active: ActivePrompt): Promise<void>;
  /** Reads the owner's persisted USER.md content. */
  readUser(ownerKey: string): Promise<UserDocument>;
  /** Stages the owner's complete USER.md content in the same authoritative file. */
  writeUser(ownerKey: string, content: string): Promise<void>;
  /** Returns the real owner USER.md path accepted by the generic Files capability. */
  readUserPath(ownerKey: string): Promise<string>;
  /** Lists initialized owners with available backing configuration for the private job scheduler. */
  listMemoryOwnerKeys(): Promise<string[]>;
  /** Tests persisted existence without initializing a missing library. */
  hasMemoryOwner(ownerKey: string): Promise<boolean>;
  /** Explicitly initializes the selected owner library while preserving existing source records. */
  createMemoryLibrary(ownerKey: string): Promise<void>;
  /** Allocates one lossless private candidate or job identity in this snapshot. */
  allocateRecordId(): Promise<string>;
  /** Reads only owner job metadata and candidates. */
  readMemoryJobState(ownerKey: string): Promise<import("./model").MemoryJobState>;
  /** Moves a legacy device cursor out of the synchronized owner record before the next job pass. */
  adoptLegacyScheduleCursor(ownerKey: string): Promise<boolean>;
  /** Writes job changes under their original exact record versions. */
  writeMemoryJobState(ownerKey: string, state: import("./model").MemoryJobState): Promise<void>;
  /** Retries failures on the selected producer, or clears them when explicitly passed null. */
  recoverFailedCandidates(ownerKey: string, producerNodeId: string | null): Promise<number>;
  /** Rebuilds source vectors through bounded durable database pages. */
  rebuildMemoryEmbeddings(ownerKey: string): Promise<number>;
  /** Ranks original document chunks without constructing source vectors during queries. */
  searchMemoryChunks(ownerKey: string, memoryId: string, query: string, count: number, start?: number): Promise<{ total: number; chunks: import("./model").DocumentChunk[] }>;
  /** Writes a complete validated owner space without replacing the separate USER.md file. */
  writeMemorySpace(ownerKey: string, space: MemorySpace): Promise<void>;
  /** Reads the complete memory space for full-record exports. */
  readMemorySpace(ownerKey: string): Promise<MemorySpace>;
  /** Imports a complete validated memory space in the same operation. */
  importMemorySpace(
    ownerKey: string,
    space: MemorySpace,
    strategy: "SKIP" | "UPDATE" | "CREATE_NEW",
  ): Promise<import("./model").MemoryImportResult>;
  /** Reads a bounded database page with filters applied before hydration. */
  readMemoryPage(ownerKey: string, options: import("./model").MemoryPageOptions): Promise<import("./model").MemoryPage>;
  /** Reads exact titles in the selected owner without scanning the corpus in TypeScript. */
  readMemoriesByTitles(ownerKey: string, titles: string[]): Promise<Memory[]>;
  /** Requires one unambiguous exact title. */
  readMemoryByTitle(ownerKey: string, title: string): Promise<Memory>;
  /** Lists stored folders without graph projection. */
  listMemoryFolders(ownerKey: string): Promise<string[]>;
  /** Returns a bounded database page and the exact snapshot exclusion count. */
  searchMemoryPage(options: MemorySearchOptions): Promise<import("./api").DomainOutput<"memory.searchWithOptions">>;
  /** Searches full records using the plugin's explicit scoring algorithm. */
  searchMemories(options: MemorySearchOptions): Promise<Memory[]>;
  /** Creates an intentional new memory with complete identity and metadata. */
  createMemory(ownerKey: string, values: MemoryValues): Promise<Memory>;
  /** Stores every field of a memory, allocating identity only for an explicit new draft. */
  saveMemory(ownerKey: string, memory: Memory): Promise<Memory>;
  /** Updates editable memory fields while preserving document records. */
  updateMemory(
    ownerKey: string,
    id: string,
    values: MemoryValues,
  ): Promise<Memory>;
  /** Combines all exact source-title matches into a new textual record and redirects their relationships. */
  mergeMemories(ownerKey: string, sourceTitles: string[], values: MemoryValues): Promise<Memory>;
  /** Deletes a memory together with its chunks and links. */
  deleteMemory(ownerKey: string, id: string): Promise<void>;
  /** Moves selected memories in the same operation. */
  moveMemories(
    ownerKey: string,
    ids: string[],
    folderPath: string,
  ): Promise<void>;
  /** Lists complete relationships, including their descriptions. */
  readMemoryLinks(ownerKey: string, filter: import("./model").MemoryLinkFilter): Promise<import("./model").MemoryLinkView[]>;
  /** Requires one stored relationship. */
  readMemoryLink(ownerKey: string, id: string): Promise<MemoryLink>;
  /** Creates a relationship whose endpoints exist in this memory space. */
  createLink(ownerKey: string, values: MemoryLinkValues): Promise<MemoryLink>;
  /** Updates all editable relationship fields. */
  updateLink(
    ownerKey: string,
    id: string,
    values: MemoryLinkUpdate,
  ): Promise<MemoryLink>;
  /** Removes one exact relationship. */
  deleteLink(ownerKey: string, id: string): Promise<void>;
  /** Reads the complete owner settings. */
  readMemorySettings(ownerKey: string): Promise<MemorySettings>;
  /** Writes the complete owner settings. */
  writeMemorySettings(
    ownerKey: string,
    settings: MemorySettings,
  ): Promise<void>;
  /** Saves settings and search weights in one owner transaction while retaining scheduler timing. */
  writeMemoryOwnerSettings(ownerKey: string, settings: MemorySettings, config: MemorySearchConfig): Promise<{ settings: MemorySettings; config: MemorySearchConfig }>;
  /** Reads all search weights and scoring mode. */
  readMemorySearchConfig(ownerKey: string): Promise<MemorySearchConfig>;
  /** Writes all search weights and scoring mode. */
  writeMemorySearchConfig(
    ownerKey: string,
    config: MemorySearchConfig,
  ): Promise<void>;
  /** Reads actual candidate counts from this owner snapshot. */
  readMemoryAutoSaveStatus(ownerKey: string): Promise<MemoryAutoSaveStatus>;
  /** Reads the persisted rebuild progress record. */
  readMemoryRebuildProgress(ownerKey: string): Promise<MemoryRebuildProgress>;
  /** Cancels a real active rebuild by recording its cancelled state. */
  cancelMemoryRebuild(ownerKey: string): Promise<void>;
  /** Restores complete backup records through this same operation. */
  restoreCharacters(
    cards: Card[],
    tags: Tag[],
  ): Promise<import("./model").BackupImportResult>;
  /** Restores complete group records through this same operation. */
  restoreGroups(groups: Group[]): Promise<import("./model").BackupImportResult>;
}

/** Separates indexed reads from full-state editing transactions. */
export interface CharacterRepositoryOwner extends Pick<
  CharacterRepository,
  | "chatBindings"
  | "readGlobalMemoryPreferences"
  | "readMemoryRecallSettings"
  | "readActive"
  | "listCharacters"
  | "listGroups"
  | "getCharacter"
  | "getGroup"
  | "getTag"
  | "getStore"
  | "listModels"
  | "listTtsConfigs"
  | "listTags"
  | "listStores"
  | "readMemorySettings"
  | "readMemorySearchConfig"
  | "readUser"
  | "readUserPath"
> {
  /** Reads the configuration directory without loading memory bodies or job relations. */
  readConfigurationSnapshot(): Promise<import("./model").Snapshot>;
  /** Reads one bounded prompt projection without opening a configuration editing session. */
  readPromptMemories(ownerKey: string): Promise<import("./forced-memory").PromptMemory[]>;
  /** Reads role presentation records without loading unrelated memory relations. */
  readSidebarDirectory(): Promise<
    Pick<import("./model").Snapshot, "cards" | "groups">
  >;
  /** Executes domain edits against a private snapshot and publishes it once on success. */
  run<T>(action: (repository: CharacterRepository) => Promise<T>): Promise<T>;
}
