import { openPlanDatabase } from "./plan_mode_plan_file.js";

const MODE_CACHE_TTL_MS = 1_000;
const enabledByChat = new Map<string, { enabled: boolean; expiresAt: number }>();
const enabledReadsByChat = new Map<string, Promise<boolean>>();

/** Reads the planning flag from synchronized plugin state. */
export async function isPlanModeEnabledForChat(chatId: string): Promise<boolean> {
  const cached = enabledByChat.get(chatId);
  if (cached !== undefined && cached.expiresAt > Date.now()) return cached.enabled;

  const existingRead = enabledReadsByChat.get(chatId);
  if (existingRead !== undefined) return existingRead;

  const pendingRead = (async () => {
    const entry = await (await openPlanDatabase()).collection("modes").get(chatId);
    if (entry !== null && entry.value !== true) {
      throw new Error("Persisted plan mode flag is invalid");
    }
    const enabled = entry !== null;
    enabledByChat.set(chatId, { enabled, expiresAt: Date.now() + MODE_CACHE_TTL_MS });
    return enabled;
  })();
  enabledReadsByChat.set(chatId, pendingRead);
  try {
    return await pendingRead;
  } finally {
    if (enabledReadsByChat.get(chatId) === pendingRead) {
      enabledReadsByChat.delete(chatId);
    }
  }
}

/** Enables planning for a chat across the device space. */
export async function enablePlanModeForChat(chatId: string): Promise<void> {
  await (await openPlanDatabase()).collection("modes").put(chatId, true);
  enabledByChat.set(chatId, { enabled: true, expiresAt: Date.now() + MODE_CACHE_TTL_MS });
}

/** Removes the synchronized planning flag for the chat. */
export async function disablePlanMode(chatId: string): Promise<void> {
  await (await openPlanDatabase()).collection("modes").remove(chatId);
  enabledByChat.set(chatId, { enabled: false, expiresAt: Date.now() + MODE_CACHE_TTL_MS });
}
