import type { DomainInput, MemoryChanges, MemoryRecord, MemoryQueryMatch, MemoryQueryResult } from "../api";
import type { DocumentChunk } from "../model";
import { parseMemoryIdentifier } from "../domain";
import { MEMORY_SEARCH_THRESHOLD } from "../memory-search";
import { lowValueText } from "../memory-quality";
import type { CallerContext, DomainCall, MemoryToolName, ToolParameters, MemoryToolResult } from "./contract";
import { formatTime, limit, optionalBoolean, optionalNumber, optionalText, requiredText, score, timeBoundary } from "./contract";

/** Preserves the original query result fields and lossless plugin relationship identities. */
export type MemoryInfo = MemoryQueryMatch;
/** Shares the exact query result contract with the public dependency API. */
export type QueryResult = MemoryQueryResult;
export interface LinkInfo { linkId: string; sourceTitle: string; targetTitle: string; linkType: string; weight: number; description: string }
interface Snapshot { seen: Set<string>; access: number; pending: Promise<void> }

/** Reject empty and generic model writes without blocking a user's manual edits or unpinning. */
function requireDurableContent(content: string): string {
  if (!content.trim() || lowValueText(content)) throw new Error("Skip this memory: greetings, acknowledgements and status alone have no durable content.");
  return content;
}

/** Owns ephemeral pagination only; all records and mutations remain in the main file repository. */
export class MemoryTools {
  private readonly snapshots = new Map<string, Map<string, Snapshot>>();
  private nextSnapshot = 0;
  private access = 0;
  /** Binds executable tools to the actual typed main-runtime dispatcher. */
  constructor(private readonly domain: DomainCall) {}

  /** Resolves one exact caller identity rather than interpreting an opaque chat context key. */
  private caller(input: ToolParameters, context: CallerContext): string {
    const explicit = optionalText(input, "caller_card_id");
    if (explicit !== undefined) {
      if (explicit.trim() === "") throw new Error("caller_card_id must not be blank");
      if (context.participantId !== null && explicit !== context.participantId) throw new Error("caller_card_id does not match the authenticated execution participant");
      return explicit;
    }
    if (context.participantId === null) throw new Error("caller_card_id or target_owner_key parameter is required");
    return context.participantId;
  }
  /** Resolves the actual persisted binding through the same domain service. */
  private async boundOwner(participantId: string): Promise<string> {
    const owner = await this.domain("memory.resolveOwner", { characterId: participantId });
    switch (owner.kind) {
      case "CHARACTER": return "character:" + owner.id;
      case "SHARED": return "shared:" + owner.id;
      default: throw new Error("Invalid memory owner kind");
    }
  }
  /** Validates an explicit owner, and enforces the selected participant's actual mount permissions. */
  private async owner(input: ToolParameters, context: CallerContext, write: boolean): Promise<string> {
    const explicit = optionalText(input, "target_owner_key");
    if (explicit !== undefined && !/^(character|shared):[^:\s]+$/.test(explicit)) throw new Error("Invalid target_owner_key");
    const selected = explicit === undefined ? await this.boundOwner(this.caller(input, context)) : explicit;
    if (context.participantId !== null) {
      const primary = await this.boundOwner(context.participantId);
      if (selected !== primary) {
        const card = await this.domain("character.get", { id: context.participantId });
        const permitted = card.sharedMemoryMounts.some(
          /** Tests the real persisted mount key and requested effect. */
          mount => "shared:" + mount.sharedMemoryId === selected && (write ? mount.writable : mount.readable),
        );
        if (!permitted) throw new Error("Memory owner access denied: " + selected);
      }
    }
    return selected;
  }
  /** Projects the historical model-facing result, keeping record identities internal to the plugin. */
  private info(ownerKey: string, memory: MemoryRecord): MemoryInfo {
    return { ownerKey, title: memory.title, content: memory.content, source: memory.source, tags: memory.tags.map(
      /** Retains actual tag names in the historical query projection. */
      tag => tag.name,
    ), createdAt: formatTime(memory.createdAt), chunkInfo: null, chunkIndices: null, alwaysInject: memory.alwaysInject };
  }
  /** Formats the original five-chunk document result with one-based display indices. */
  private formatChunks(title: string, total: number, chunks: DocumentChunk[]): string {
    return "Document: " + title + "\n" + chunks.slice(0, 5).map(
      /** Uses real persisted chunk indices instead of reindexing the selected subset. */
      chunk => "Chunk " + (chunk.chunkIndex + 1) + "/" + total + ":\n" + chunk.content,
    ).join("\n---\n");
  }
  /** Allocates or reuses owner-scoped pagination under the original snapshot contract. */
  private snapshot(ownerKey: string, requested: string | undefined): { id: string; state: Snapshot; created: boolean } {
    let snapshots = this.snapshots.get(ownerKey);
    if (snapshots === undefined) { snapshots = new Map(); this.snapshots.set(ownerKey, snapshots); }
    const id = requested === undefined ? "memory-query-" + (++this.nextSnapshot) : requested;
    if (id.trim() === "") throw new Error("snapshot_id must not be blank");
    let state = snapshots.get(id); const created = state === undefined;
    if (state === undefined) { state = { seen: new Set(), access: ++this.access, pending: Promise.resolve() }; snapshots.set(id, state); }
    state.access = ++this.access;
    while (snapshots.size > 32) {
      let oldestKey: string | undefined, oldest = Infinity;
      for (const [key, item] of snapshots) if (key !== id && item.access < oldest) { oldest = item.access; oldestKey = key; }
      if (oldestKey === undefined) throw new Error("Query snapshot index is inconsistent");
      snapshots.delete(oldestKey);
    }
    return { id, state, created };
  }
  /** Sends only supplied relationship filters across the validated domain boundary. */
  private readLinks(ownerKey: string, input: ToolParameters, count: number) {
    const request: DomainInput<"memory.links"> = { ownerKey, limit: count };
    for (const [parameter, field] of [["link_id", "linkId"], ["source_title", "sourceTitle"], ["target_title", "targetTitle"], ["link_type", "linkType"]] as const) {
      const value = optionalText(input, parameter); if (value !== undefined) request[field] = field === "linkId" ? parseMemoryIdentifier(value, parameter) : value;
    }
    return this.domain("memory.links", request);
  }
  /** Resolves only the requested relationship and rejects an ambiguous title pair. */
  private async link(ownerKey: string, input: ToolParameters): Promise<import("../model").MemoryLinkView> {
    if (optionalText(input, "link_id") === undefined) { requiredText(input, "source_title"); requiredText(input, "target_title"); }
    const { links } = await this.readLinks(ownerKey, input, 2);
    if (links.length === 0) throw new Error("No matching link found");
    if (links.length !== 1) throw new Error("Multiple links matched. Provide link_id or a more specific link_type.");
    return links[0];
  }
  /** Projects the selected relationship without reconstructing an owner-wide graph. */
  private linkInfo(link: import("../model").MemoryLinkView): LinkInfo {
    return { linkId: link.id, sourceTitle: link.sourceTitle, targetTitle: link.targetTitle, linkType: link.type_, weight: link.weight, description: link.description };
  }
  /** Executes all twelve migrated tools without a Core domain executor or persistence shortcut. */
  async execute<N extends MemoryToolName>(operation: N, input: ToolParameters, context: CallerContext): Promise<MemoryToolResult<N>>;
  /** Executes the selected tool using the actual shared memory domain service. */
  async execute(operation: MemoryToolName, input: ToolParameters, context: CallerContext): Promise<MemoryToolResult> {
    if (operation === "get_memory_owner_key") return this.boundOwner(this.caller(input, context));
    const write = !["query_memory", "get_memory_by_title", "query_memory_links"].some(
      /** Classifies only the declared read tools. */
      name => name === operation,
    );
    const ownerKey = await this.owner(input, context, write);
    switch (operation) {
      case "query_memory": return this.query(ownerKey, input);
      case "get_memory_by_title": return this.byTitle(ownerKey, input);
      case "create_memory": {
        const contentType = optionalText(input, "content_type"), source = optionalText(input, "source"), folderPath = optionalText(input, "folder_path"), tags = optionalText(input, "tags"), alwaysInject = optionalBoolean(input, "always_inject");
        const result = await this.domain("memory.create", { ownerKey, values: {
          title: requiredText(input, "title"), content: requireDurableContent(requiredText(input, "content")),
          contentType: contentType ?? "text/plain", source: source ?? "ai_created", alwaysInject: alwaysInject ?? false,
          folderPath: folderPath ?? null, tags: tags === undefined ? [] : this.tags(tags),
        } });
        return "Successfully created memory: '" + result.item.title + "' (UUID: " + result.item.uuid + ")";
      }
      case "update_memory": {
        const oldTitle = requiredText(input, "old_title"), current = await this.domain("memory.get", { ownerKey, title: oldTitle }), changes: MemoryChanges = {};
        for (const [parameter, field] of [["new_title", "title"], ["content", "content"], ["content_type", "contentType"], ["source", "source"], ["folder_path", "folderPath"]] as const) {
          const value = optionalText(input, parameter); if (value !== undefined) changes[field] = value;
        }
        for (const field of ["credibility", "importance"] as const) { const value = score(input, field); if (value !== undefined) changes[field] = value; }
        const alwaysInject = optionalBoolean(input, "always_inject"); if (alwaysInject !== undefined) changes.alwaysInject = alwaysInject;
        if (changes.content !== undefined || alwaysInject) requireDurableContent(changes.content ?? current.item.content);
        const tags = optionalText(input, "tags"); if (tags !== undefined) changes.tags = this.tags(tags);
        if (Object.keys(changes).length === 0) throw new Error("At least one memory change must be provided");
        const updated = await this.domain("memory.update", { ownerKey, originalTitle: oldTitle, expectedId: current.item.id, changes });
        return "Successfully updated memory from '" + oldTitle + "' to '" + updated.item.title + "'";
      }
      case "delete_memory": {
        const title = requiredText(input, "title"), memory = await this.domain("memory.get", { ownerKey, title });
        await this.domain("memory.delete", { ownerKey, id: memory.item.id }); return "Successfully deleted memory: '" + title + "'";
      }
      case "move_memory": return this.move(ownerKey, input);
      case "update_user_preferences": await this.domain("memory.user.write", { ownerKey, content: requiredText(input, "content") }); return "Successfully updated USER.md";
      case "link_memories": {
        const sourceTitle = requiredText(input, "source_title"), targetTitle = requiredText(input, "target_title"), linkType = optionalText(input, "link_type"), weight = score(input, "weight"), description = optionalText(input, "description");
        const result = await this.domain("memory.link.create", { ownerKey, sourceTitle, targetTitle, linkType: linkType === undefined ? "related" : linkType, weight: weight === undefined ? 0.5 : weight, description: description === undefined ? "" : description });
        return { sourceTitle, targetTitle, linkType: result.link.type_, weight: result.link.weight, description: result.link.description };
      }
      case "query_memory_links": return this.links(ownerKey, input);
      case "update_memory_link": {
        const link = await this.link(ownerKey, input), changes: { linkType?: string; weight?: number; description?: string } = {};
        const type = optionalText(input, "new_link_type"), weight = score(input, "weight"), description = optionalText(input, "description");
        if (type !== undefined) { if (type.trim() === "") throw new Error("new_link_type must not be blank"); changes.linkType = type; }
        if (weight !== undefined) changes.weight = weight; if (description !== undefined) changes.description = description;
        if (Object.keys(changes).length === 0) throw new Error("At least one of new_link_type, weight, description must be provided");
        const result = await this.domain("memory.link.update", { ownerKey, linkId: link.id, changes });
        return { totalCount: 1, links: [this.linkInfo({ ...link, ...result.link })] };
      }
      case "delete_memory_link": {
        const link = await this.link(ownerKey, input); await this.domain("memory.link.delete", { ownerKey, linkId: link.id }); return "Successfully deleted memory link: " + link.id;
      }
      default: throw new Error("Unknown memory tool: " + operation);
    }
  }
  /** Splits the original comma-delimited tag contract without touching stored tag identities. */
  private tags(value: string): string[] { return value.split(",").map(
    /** Normalizes only delimiters and surrounding authored tag whitespace. */
    tag => tag.trim(),
  ).filter(
    /** Excludes empty tag entries as declared by the tool contract. */
    tag => tag !== "",
  ); }
  /** Serializes each snapshot through search and successful document projection before recording exclusions. */
  private async query(ownerKey: string, input: ToolParameters): Promise<QueryResult> {
    const query = requiredText(input, "query"), count = limit(input, 20);
    const threshold = optionalNumber(input, "threshold"), folder = optionalText(input, "folder_path");
    const alwaysInject = optionalBoolean(input, "always_inject");
    if (threshold !== undefined && threshold < 0) throw new Error("Invalid threshold. Expected number >= 0.");
    const start = timeBoundary(input, "start_time"), end = timeBoundary(input, "end_time");
    if (start !== null && end !== null && start > end) throw new Error("start_time must not be after end_time");
    const snapshot = this.snapshot(ownerKey, optionalText(input, "snapshot_id"));
    // The repository limits pages before returning them, so lock before reading
    // exclusions to let concurrent callers receive different, fully filled pages.
    const previous = snapshot.state.pending;
    let release!: () => void;
    snapshot.state.pending = new Promise<void>(resolve => { release = resolve; });
    await previous;
    try {
      const excludeIds = [...snapshot.state.seen].map(/** Removes the exact selected owner namespace. */ identity => identity.slice(ownerKey.length + 1));
      const result = await this.domain("memory.searchWithOptions", { ownerKey, query, limit: count, excludeIds,
        ...(alwaysInject === undefined ? {} : { alwaysInject }),
        folderPath: folder === undefined ? null : folder, relevanceThreshold: threshold === undefined ? MEMORY_SEARCH_THRESHOLD : threshold,
        createdAtStartMs: start, createdAtEndMs: end });
      if (result.ownerKey !== ownerKey) throw new Error("Memory search owner does not match the requested owner");
      const returned = result.items;
      const memories: MemoryInfo[] = [];
      for (const memory of returned) {
        const info = this.info(ownerKey, memory);
        if (memory.isDocumentNode) {
          const document = result.documents.find(/** Resolves the selected document's database results. */ item => item.memoryId === memory.id);
          if (document === undefined) throw new Error("Memory search omitted a selected document's chunks");
          const { total, chunks } = document;
          info.content = query.trim() === "*" || count > 20 ? "Document: " + memory.title + " (" + total + " chunks)" : this.formatChunks(memory.title, total, chunks);
          if (chunks.length !== 0) {
            info.chunkInfo = "Chunks " + chunks.slice(0, 5).map(
              /** Displays the original one-based document positions. */
              chunk => chunk.chunkIndex + 1,
            ).join(", ") + "/" + total;
            info.chunkIndices = chunks.map(
              /** Retains zero-based persisted indices for subsequent selectors. */
              chunk => chunk.chunkIndex,
            );
          }
        }
        memories.push(info);
      }
      for (const memory of returned) snapshot.state.seen.add(ownerKey + ":" + memory.id);
      snapshot.state.access = ++this.access;
      return { memories, snapshotId: snapshot.id, snapshotCreated: snapshot.created, excludedBySnapshotCount: result.excludedBySnapshotCount };
    } finally {
      // A rejected search must neither consume memory IDs nor strand later calls.
      release();
    }
  }
  /** Reads an exact title or validates the original one-based document query/index/range parameters. */
  private async byTitle(ownerKey: string, input: ToolParameters): Promise<QueryResult | string> {
    const title = requiredText(input, "title"), result = await this.domain("memory.get", { ownerKey, title }), memory = result.item;
    if (!memory.isDocumentNode) return { memories: [this.info(ownerKey, memory)], snapshotId: null, snapshotCreated: false, excludedBySnapshotCount: 0 };
    const query = optionalText(input, "query"), index = optionalNumber(input, "chunk_index"), range = optionalText(input, "chunk_range");
    const supplied = [query !== undefined, index !== undefined, range !== undefined].filter(
      /** Counts explicitly supplied selectors instead of guessing precedence. */
      value => value,
    ).length;
    if (supplied > 1) throw new Error("Specify exactly one of query, chunk_range or chunk_index");
    if (query !== undefined && query.trim() === "") throw new Error("query must not be blank");
    let start = 1, end = 0;
    if (range !== undefined) { const parsed = /^(\d+)-(\d+)$/.exec(range); if (parsed === null) throw new Error("Invalid chunk_range. Expected start-end"); start = Number(parsed[1]); end = Number(parsed[2]); }
    else if (index !== undefined) { start = index; end = index; }
    if (!Number.isSafeInteger(start) || !Number.isSafeInteger(end) || start < 1 || (supplied > 0 && query === undefined && start > end)) throw new Error("Chunk range out of bounds");
    const { total, chunks: selected } = await this.domain("memory.chunks", { ownerKey, memoryId: memory.id, query: query === undefined ? "*" : query, count: query === undefined ? Math.min(5, Math.max(0, end - start + 1)) : Math.min(200, limit(input, 20)), start: start - 1 });
    if (supplied === 0) return "Document: " + title + " (" + total + " chunks). Specify query, chunk_range (1-based start-end) or chunk_index (1-based).";
    if (query === undefined && end > total) throw new Error("Chunk range out of bounds. Valid range: 1-" + total);
    if (selected.length === 0) throw new Error("No matching chunks found");
    return this.formatChunks(title, total, selected);
  }
  /** Moves the exact title/folder intersection through a single domain mutation. */
  private async move(ownerKey: string, input: ToolParameters): Promise<string> {
    const target = optionalText(input, "target_folder_path"), source = optionalText(input, "source_folder_path"), titles = optionalText(input, "titles");
    if (target === undefined) throw new Error("target_folder_path parameter is required");
    if (source === undefined && titles === undefined) throw new Error("Provide titles and/or source_folder_path to select memories to move");
    const names = titles === undefined ? null : new Set(titles.split(/[,\n|]/).map(
      /** Retains the original three title delimiters. */
      title => title.trim(),
    ).filter(
      /** Rejects delimiter-only selection instead of selecting all memories. */
      title => title !== "",
    ));
    if (names !== null && names.size === 0) throw new Error("titles must select at least one memory");
    let moved = 0, after: string | undefined;
    for (;;) {
      const page = await this.domain("memory.list", { ownerKey, ...(source === undefined ? {} : { folderPath: source }), ...(names === null ? {} : { titles: [...names] }), ...(after === undefined ? {} : { after }), limit: 200 });
      if (page.items.length === 0) break;
      moved += (await this.domain("memory.move", { ownerKey, ids: page.items.map(memory => memory.id), folderPath: target })).moved;
      after = page.items[page.items.length - 1].id;
    }
    if (moved === 0) throw new Error("No matching memories found to move");
    return "Successfully moved " + moved + " memories to '" + target + "'";
  }
  /** Queries actual directed relationships with precise filters and the original 200-result cap. */
  private async links(ownerKey: string, input: ToolParameters): Promise<{ totalCount: number; links: LinkInfo[] }> {
    const result = await this.readLinks(ownerKey, input, Math.min(limit(input, 20), 200));
    return { totalCount: result.links.length, links: result.links.map(link => this.linkInfo(link)) };
  }
}
