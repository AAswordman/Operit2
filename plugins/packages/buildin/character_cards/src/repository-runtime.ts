import type { CharacterDirectories } from "./model";
import { DatabaseCharacterRepository } from "./storage/database";
import { repairCharacterInitialization, type InitializationRecoverySource } from "./storage/initialization";
import { traceCharacterLoad } from "./diagnostics";

let directories: CharacterDirectories | null = null;
let repairing = false;
let repository: Promise<DatabaseCharacterRepository> | undefined;

/** Connects external catalogs before any main-runtime caller opens the repository. */
export function connectDirectorySources(sources: CharacterDirectories): void {
  if (repository !== undefined || directories !== null) throw new Error("External directory readers must be connected exactly once before service initialization");
  directories = sources;
}

/** Shares an in-flight or successful open, never a rejected handle. */
function openRepository(work: () => Promise<DatabaseCharacterRepository>): Promise<DatabaseCharacterRepository> {
  const pending = Promise.resolve().then(work).catch(error => {
    if (repository === pending) repository = undefined;
    throw error;
  });
  repository = pending;
  return pending;
}

/** Owns migration, first-install initialization and all handles for this main runtime. */
export function getRepository(): Promise<DatabaseCharacterRepository> {
  return repository ?? openRepository(() => traceCharacterLoad(1, "repository.open", () => DatabaseCharacterRepository.open(directories)));
}

/** Serializes explicit repair with any opener already in progress. */
export async function recoverRepository(source: InitializationRecoverySource | null): Promise<DatabaseCharacterRepository> {
  if (repairing) throw new Error("已有初始化或修复请求正在执行。");
  if (repository !== undefined) {
    const ready = await repository.then(() => true, () => false);
    if (ready) throw new Error("角色卡服务已经正常运行，无需修复初始化。");
    if (repository !== undefined) throw new Error("已有初始化或修复请求正在执行。");
  }
  repairing = true;
  return openRepository(async () => {
    if (source !== null) await repairCharacterInitialization(source);
    return DatabaseCharacterRepository.open(directories);
  }).finally(() => { repairing = false; });
}
