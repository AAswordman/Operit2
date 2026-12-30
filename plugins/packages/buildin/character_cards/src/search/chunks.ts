import type { CharacterMemoryDatabase } from "../storage/memory";
import type { Memory, DocumentChunk, MemorySearchConfig } from "../model";
import type { SourceEmbedding } from "../memory-jobs/embeddings";
import { lexicalTerms } from "../memory-search";
import { withSearchIndex, type SearchOwner } from "./repair";

/** Uses the same source vectors and tokenization as parent-memory retrieval. */
export function searchDocumentChunks(database: CharacterMemoryDatabase, owner: SearchOwner, memory: Memory, query: string,
    count: number, config: MemorySearchConfig, embedding: SourceEmbedding | null): Promise<{ total: number; chunks: DocumentChunk[] }> {
  return withSearchIndex(database, owner, memory, embedding, async (index, scope) => {
    const ids = index.chunkIds.get(memory.uuid), scores = new Map<string, number>();
    if (!ids) return { total: 0, chunks: [] };
    if (config.keywordWeight > 0) {
      const matches = await index.textMatches(lexicalTerms(query), "chunks", false, memory.uuid);
      for (const id of matches.keys()) scores.set(id, config.keywordWeight);
    }
    if (embedding !== null) {
      const semantic = index.semantic(embedding, scope, count, new Set(), memory.uuid);
      index.scoreCandidates(embedding, [...scores.keys()].slice(0, Math.max(256, count * 4)), semantic, true);
      for (const [id, similarity] of semantic) scores.set(id, (scores.get(id) ?? 0) + config.vectorWeight * similarity);
    }
    const selected = [...scores.keys()].filter(id => scores.get(id)! > 0)
      .sort((a, b) => scores.get(b)! - scores.get(a)! || index.chunks.get(a)!.chunkIndex - index.chunks.get(b)!.chunkIndex)
      .slice(0, count);
    const keys = selected.map(id => index.ownerKey + "/" + id);
    const entries = keys.length ? await database.getMany<{ record: DocumentChunk }>("chunks", keys) : [];
    if (entries.some((entry, offset) => entry === null || entry.version !== index.sources.get("chunks/" + selected[offset])?.version)) return null;
    return { total: ids.size, chunks: entries.map(entry => entry!.value.record) };
  });
}
