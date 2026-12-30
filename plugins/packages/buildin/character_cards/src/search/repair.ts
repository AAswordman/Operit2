import { EmbeddingError } from "../memory-jobs/failures";
import type { Storage } from "../../../../../types/v201/storage";
import type { DocumentChunk, Memory, MemorySearchOptions, MemorySettings } from "../model";
import { embedTexts, type SourceEmbedding } from "../memory-jobs/embeddings";
import type { CharacterMemoryDatabase } from "../storage/memory";
import { storedValue } from "../storage/records";
import { withMemoryIndex, type MemoryIndex, type Scope, type Source } from "./state";

export type SearchOwner = Storage.Entry<{ ownerKey: string; settings: MemorySettings }>;
type SourceRow = Storage.ListedEntry<{ record: Memory | DocumentChunk; embedding?: SourceEmbedding | null }>;
const repairs = new WeakMap<MemoryIndex, Promise<void>>();

/** Writes a page for both manual rebuilds and automatic repairs, guarding the original owner and sources. */
export async function writeSourceVectors(database: CharacterMemoryDatabase, owner: SearchOwner,
    collection: Source["collection"], rows: SourceRow[], query?: SourceEmbedding): Promise<void> {
  const texts = rows.map(({ value: { record } }) => "isDocumentNode" in record && record.isDocumentNode ? record.title : record.content);
  const embeddings = await embedTexts(texts, owner.value.settings);
  if (query && embeddings.some(item => item.space !== query.space || item.vector.length !== query.vector.length)) {
    throw new EmbeddingError("response");
  }
  const guard = { collection: "owners", key: owner.value.ownerKey, expectedVersion: owner.version };
  for (let start = 0; start < rows.length; start += 64) {
    await database.commit(rows.slice(start, start + 64).map((row, offset) => ({
      op: "put", collection, key: row.key, expectedVersion: row.version,
      value: storedValue({ ...row.value, embedding: embeddings[start + offset] }),
    })), [guard]);
  }
}

/** Reads only stale bodies, leaving changed or removed records for the next journal refresh. */
async function repairSources(index: MemoryIndex, owner: SearchOwner, query: SourceEmbedding, sources: Source[]): Promise<void> {
  for (const collection of ["memories", "chunks"] as const) {
    const selected = sources.filter(source => source.collection === collection);
    for (let start = 0; start < selected.length; start += 256) {
      const page = selected.slice(start, start + 256);
      const keys = page.map(source => index.ownerKey + "/" + source.id);
      const entries = await index.database.getMany<SourceRow["value"]>(collection, keys);
      const rows: SourceRow[] = [];
      entries.forEach((entry, offset) => {
        if (entry?.version === page[offset].version) rows.push({ key: keys[offset], ...entry });
      });
      if (rows.length) await writeSourceVectors(index.database, owner, collection, rows, query);
    }
  }
}

/** Shares in-flight work and waits for HTTP outside the index queue. A changed result page requests a fresh read. */
export async function withSearchIndex<T>(database: CharacterMemoryDatabase, owner: SearchOwner,
    target: MemorySearchOptions | Memory, query: SourceEmbedding | null,
    read: (index: MemoryIndex, scope: Scope) => Promise<T | null>): Promise<T> {
  for (let attempt = 0; attempt < 3; attempt++) {
    const step = await withMemoryIndex(database, owner.value.ownerKey, async index => {
      const document = "uuid" in target;
      const scope = document ? { ids: new Set([target.id]), restricted: true } : index.scope(target);
      if (query) {
        const stale = index.staleSources(query, scope, document);
        if (stale.length) {
          let repair = repairs.get(index);
          if (!repair) {
            repair = repairSources(index, owner, query, stale).finally(() => repairs.delete(index));
            repairs.set(index, repair);
          }
          return { repair };
        }
      }
      return { result: await read(index, scope) };
    });
    if (step.repair) await step.repair;
    else if (step.result !== null) return step.result;
  }
  throw new Error("Memory records changed repeatedly during retrieval");
}
