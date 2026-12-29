import { EmbeddingError, embeddingFailure } from "./failures";
import type { CharacterRepository } from "../canonical";
import type { MemoryEmbedding, MemorySettings } from "../model";
import { assertInteger, assertObject, assertString, requireId, requireName } from "../validation";

/** Stores one normalized vector with its exact source input and provider space. */
export interface SourceEmbedding { space: string; text: string; vector: number[] }

/** Rejects malformed, zero and unbounded vectors before they enter the ANN index. */
export function validVector(value: unknown): value is number[] {
  if (!Array.isArray(value) || value.length === 0) return false;
  let norm = 0;
  for (const component of value) {
    if (!Number.isFinite(component)) return false;
    norm += component * component;
  }
  return Number.isFinite(norm) && norm > 0;
}

/** Validates one persisted real embedding rather than accepting a placeholder vector. */
export function assertEmbedding(value: unknown): asserts value is MemoryEmbedding {
  assertObject(value, "embedding");
  requireId(value.id, "embedding id");
  requireName(value.endpoint, "embedding endpoint");
  requireName(value.model, "embedding model");
  assertString(value.text, "embedding text");
  assertInteger(value.updatedAt, "embedding timestamp", 0);
  if (!validVector(value.vector)) throw new Error("Embedding vector has an invalid norm");
}

/** Identifies a provider and normalization contract independently of API credentials. */
export function embeddingSpace(settings: MemorySettings): string {
  if (!settings.cloudEmbeddingEnabled) throw new Error("Cloud embedding is disabled");
  const endpoint = settings.cloudEmbeddingEndpoint.trim().replace(/\/+$/, "");
  if (!/^https?:\/\/[^/\s]+/u.test(endpoint) || !settings.cloudEmbeddingModel.trim()) throw new EmbeddingError("configuration");
  return JSON.stringify([endpoint, settings.cloudEmbeddingModel.trim(), "unit-v1"]);
}

/** Validates finite provider components and normalizes once at the write boundary. */
function normalize(value: unknown): number[] {
  if (!validVector(value)) throw new Error("Embedding vector has an invalid norm");
  const length = Math.sqrt(value.reduce((sum, component) => sum + component * component, 0));
  return value.map(/** Normalizes provider components for database dot-product search. */ component => component / length);
}

/** Validates indexed results without exposing the original response through parser errors. */
function decodeVectors(content: unknown, count: number): number[][] {
  try {
    assertString(content, "embedding response");
    const payload: unknown = JSON.parse(content);
    assertObject(payload, "embedding response");
    if (!Array.isArray(payload.data) || payload.data.length !== count) throw new Error("Embedding response count does not match the request");
    const vectors: number[][] = [];
    const seen = new Set<number>();
    for (const item of payload.data) {
      assertObject(item, "embedding response item");
      assertInteger(item.index, "embedding response index", 0);
      if (item.index >= count || seen.has(item.index)) throw new Error("Embedding response has duplicate or invalid input indices");
      seen.add(item.index);
      vectors[item.index] = normalize(item.embedding);
    }
    return vectors;
  } catch {
    throw new EmbeddingError("response");
  }
}

/** Requests indexed batches through the shared HTTP host with four bounded concurrent workers. */
export async function embedTexts(texts: readonly string[], settings: MemorySettings): Promise<SourceEmbedding[]> {
  const space = embeddingSpace(settings), [endpoint, model] = JSON.parse(space) as [string, string, string];
  const result: SourceEmbedding[] = new Array(texts.length);
  const headers: Record<string, string> = { "Content-Type": "application/json" };
  if (settings.cloudEmbeddingApiKey !== "") headers.Authorization = "Bearer " + settings.cloudEmbeddingApiKey;
  const batchSize = settings.cloudEmbeddingBatchSize;
  assertInteger(batchSize, "Embedding 每批条数", 1);
  let next = 0;
  /** Computes disjoint batches without holding any repository or SQLite transaction. */
  async function worker(): Promise<void> {
    while (next < texts.length) {
      const start = next; next += batchSize;
      const batch = texts.slice(start, start + batchSize);
      const response = await Tools.Net.http({
        url: endpoint.endsWith("/embeddings") ? endpoint : endpoint + "/embeddings",
        method: "POST", headers, body: JSON.stringify({ input: batch, model, encoding_format: "float" }),
        connect_timeout: 30, read_timeout: 60, follow_redirects: true, ignore_ssl: false, responseType: "text", validateStatus: false,
      }).catch(() => { throw new EmbeddingError("unavailable"); });
      const status = response.statusCode;
      if (status < 200 || status >= 300) throw new EmbeddingError(embeddingFailure(status), status);
      const vectors = decodeVectors(response.content, batch.length);
      batch.forEach((text, index) => { result[start + index] = { space, text, vector: vectors[index] }; });
    }
  }
  const workers = await Promise.allSettled(Array.from({ length: Math.min(4, Math.ceil(texts.length / batchSize)) }, worker));
  for (const worker of workers) if (worker.status === "rejected") throw worker.reason;
  const dimensions = result[0]?.vector.length;
  for (const embedding of result) if (embedding.vector.length !== dimensions) throw new EmbeddingError("response");
  return result;
}

/** Rebuilds persisted source vectors through version-checked database pages. */
export function rebuildMemoryEmbeddings(ownerKey: string, repository: CharacterRepository): Promise<number> {
  return repository.rebuildMemoryEmbeddings(ownerKey);
}
