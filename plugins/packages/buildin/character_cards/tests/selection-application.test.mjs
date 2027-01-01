import assert from "node:assert/strict";
import test from "node:test";
import path from "node:path";
import { createDiskHarness } from "./disk-files.mjs";
import { loadModule, plain } from "./runtime.mjs";

const application = loadModule("src/selection-application.ts"), drafts = loadModule("src/drafts.ts");

/** Supplies controlled independent-ID boundaries only for local application tests, not a production SDK or DTO. */
function independentConfigurations() {
  const calls = [], themes = new Set(["theme-one", "theme-two", "group-theme"]);
  const current = { theme: "theme-one", tts: "tts-one" }, faults = new Map();
  /** Models one actual boundary acknowledgement, including an explicitly injected post-write failure. */
  async function apply(type, id) {
    calls.push({ type: "apply-" + type, id }); current[type] = id;
    if (faults.has(type)) { const failure = faults.get(type); faults.delete(type); throw failure; }
  }
  const access = {
    /** Supplies explicit test-only presentation rows, never a production SDK Theme schema or stored values. */
    async readThemeChoices() { return [...themes].map(
      /** Labels each declared independent test ID without creating a replacement role-owned theme. */
      id => ({ id, label: id }),
    ); },
    /** Applies this exact controlled test ID; the production SDK adapter is not supplied by this fixture. */
    applyTheme: id => apply("theme", id),
    /** Applies this exact controlled test ID without copying any role values to its independent store. */
    applyTts: id => apply("tts", id),
  };
  return { access, calls, current,
    /** Injects a write-then-reject scenario so a test cannot wrongly assert cross-store atomicity. */
    failAfterWrite(type, failure) { assert.equal(faults.has(type), false); faults.set(type, failure); },
  };
}

/** Initializes actual plugin files and a complete record whose independent references are explicitly declared. */
async function environment(t, themeConfigId = "theme-two", ttsConfigId = "tts-two") {
  const disk = await createDiskHarness(t, { legacyIdentity: "default" }), owner = await loadModule("src/storage/database.ts", disk.globals).DatabaseCharacterRepository.open();
  const card = await owner.run(
    /** Persists a real plugin role record while keeping the product initial active selection unchanged. */
    repository => repository.createCharacter({ ...plain(drafts.createCharacterDraft()), name: "Actual file application role", themeConfigId, ttsConfigId }),
  );
  const config = independentConfigurations(), coordinator = application.createSelectionApplication(config.access);
  disk.clearCalls();
  return { disk, owner, card, config, coordinator, statePath: path.join(disk.directory, "character-memory/state.json") };
}

/** Saves the active actor and reads settings in the same operation. */
function commitActive(env, selection = "card:" + env.card.id) {
  return env.coordinator.commit(
    () => env.owner.run(
      async repository => {
        const references = await application.readSelectionReferences(repository, selection);
        const value = selection.startsWith("card:") ? { CharacterCard: { id: selection.slice(5) } } : { CharacterGroup: { id: selection.slice(6) } };
        await repository.writeActive(value); return { references, value };
      },
    ),
  );
}

/** Reads actual published state bytes outside the plugin IO adapter, not a cached or fixture active value. */
async function state(env) { return JSON.parse((await env.disk.stateBytes()).toString("utf8")); }

test("selection saves the actor and applies preferences once", async t => {
  const env = await environment(t); const result = await commitActive(env);
  assert.deepEqual(plain(result), { CharacterCard: { id: env.card.id } });
  assert.deepEqual((await state(env)).active, plain(result));
  assert.deepEqual(env.config.calls, [
    { type: "apply-theme", id: "theme-two" }, { type: "apply-tts", id: "tts-two" },
  ]);
  assert.deepEqual(env.config.current, { theme: "theme-two", tts: "tts-two" });
});

test("failed preferences preserve selection and allow both settings to run", async t => {
  for (const type of ["theme", "tts"]) {
    const env = await environment(t);
    env.config.failAfterWrite(type, new Error(type));
    const selected = await commitActive(env);
    assert.deepEqual((await state(env)).active, plain(selected));
    assert.deepEqual(env.config.calls.map(call => call.type), ["apply-theme", "apply-tts"]);
  }
});
test("explicit null references change only the actual selection and make no config calls", async t => {
  const env = await environment(t, null, null); await commitActive(env);
  assert.deepEqual(env.config.calls, []); assert.deepEqual(env.config.current, { theme: "theme-one", tts: "tts-one" });
  assert.deepEqual((await state(env)).active, { CharacterCard: { id: env.card.id } });
});

/** A role group owns its theme and never reads or applies its members' independent speech or theme refs. */
test("group application uses only its own independent theme and never infers first-member TTS", async t => {
  const env = await environment(t), group = await env.owner.run(
    /** Saves an actual role group whose member references deliberately differ from its own theme. */
    repository => repository.createGroup({ ...plain(drafts.createGroupDraft()), name: "Actual independent group", themeConfigId: "group-theme", members: [{ characterCardId: env.card.id, orderIndex: 0 }] }),
  );
  env.disk.clearCalls(); await commitActive(env, "group:" + group.id);
  assert.deepEqual(env.config.calls, [{ type: "apply-theme", id: "group-theme" }]);
  assert.deepEqual(env.config.current, { theme: "group-theme", tts: "tts-one" });
  assert.deepEqual((await state(env)).active, { CharacterGroup: { id: group.id } });
});

/** A selection owner error is propagated unchanged; no independent application is allowed without confirmation. */
test("failed real selection publication propagates the original IO error and performs zero config apply", async t => {
  const env = await environment(t), original = new Error("Actual selection file write rejected"); env.disk.failNext("storage.preferences.edit", original);
  await assert.rejects(commitActive(env),
    /** Preserves the genuine file-owner rejection instead of inventing a successful selection receipt. */
    failure => failure === original,
  );
  assert.deepEqual((await state(env)).active, { CharacterCard: { id: "default" } });
  assert.deepEqual(env.config.calls, []);
});

test("a missing actor prevents selection and preference changes", async t => {
  const env = await environment(t);
  await assert.rejects(commitActive(env, "card:missing"));
  assert.deepEqual((await state(env)).active, { CharacterCard: { id: "default" } });
  assert.deepEqual(env.config.calls, []);
});
