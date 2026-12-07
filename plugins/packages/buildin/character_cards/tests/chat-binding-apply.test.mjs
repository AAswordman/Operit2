import assert from "node:assert/strict";
import test from "node:test";
import { selectorEnvironment } from "./selector-environment.mjs";
import { loadModule, plain } from "./runtime.mjs";

const { parseActivePromptCommand, parseCharacterCommand } = loadModule("src/commands.ts");

/** Opens the registered runtime with one real card activated as the persisted selection. */
async function environment(t) {
  const runtime = await selectorEnvironment(t, {});
  const card = await runtime.api("character.create", { values: { name: "Apply target role" } });
  await runtime.api("activePrompt.setCard", { id: card.id });
  runtime.disk.clearCalls();
  return { runtime, card };
}

/** Adopted empty conversations rebind to the persisted active selection through the apply command. */
test("applyActive writes the persisted active selection as the chat binding", async t => {
  const { runtime, card } = await environment(t);
  assert.deepEqual(plain(parseActivePromptCommand(["apply", "selector-chat"])), {
    kind: "domain", operation: "chat.configuration.binding.applyActive", payload: { chatId: "selector-chat" },
  });
  const bound = plain(await runtime.api("chat.configuration.binding.applyActive", { chatId: "selector-chat" }));
  assert.deepEqual(bound, { chatId: "selector-chat", selection: "card:" + card.id });
  assert.deepEqual(await runtime.binding("selector-chat"), { version: 1, selection: "card:" + card.id });
});

/** The binding tracks later active changes, including the model-only fallback. */
test("applyActive follows the active selection to model-only state", async t => {
  const { runtime } = await environment(t);
  await runtime.api("chat.configuration.binding.applyActive", { chatId: "selector-chat" });
  await runtime.api("activePrompt.setModel", {});
  const bound = plain(await runtime.api("chat.configuration.binding.applyActive", { chatId: "selector-chat" }));
  assert.equal(bound.selection, "model:chat");
  assert.deepEqual(await runtime.binding("selector-chat"), { version: 1, selection: "model:chat" });
});

/** Unknown chats are rejected instead of silently writing orphan bindings. */
test("applyActive rejects unknown chats", async t => {
  const { runtime } = await environment(t);
  await assert.rejects(
    runtime.api("chat.configuration.binding.applyActive", { chatId: "unregistered-chat" }),
  );
  assert.equal(await runtime.binding("unregistered-chat"), null, "no binding may be written");
});

/** /character choose resolves by exact unique name and activates without touching bindings. */
test("character choose parses to the name-based activation invocation", () => {
  assert.deepEqual(plain(parseCharacterCommand(["choose", "Some Role"])), {
    kind: "domain", operation: "activePrompt.activateForChat",
    payload: { characterCardName: "Some Role", characterGroupId: null },
  });
  assert.throws(() => parseActivePromptCommand(["apply", "chat-one", "extra"]), /usage: operit2 active-prompt apply/,
    "apply takes exactly one chat id");
});
