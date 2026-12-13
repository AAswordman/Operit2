import assert from "node:assert/strict";
import test from "node:test";
import { createDiskHarness } from "./disk-files.mjs";
import { loadModule, plain } from "./runtime.mjs";

/** Opens the production database repository against the generic SQLite host adapter. */
async function open(disk) { return loadModule("src/storage/database.ts", disk.globals).DatabaseCharacterRepository.open(); }
/** Creates complete editable values using the plugin's actual new-character form. */
function card(name) { return { ...plain(loadModule("src/drafts.ts").createCharacterDraft()), name, characterSetting: "Persisted character" }; }

test("character drafts and legacy records normalize a safe non-negative sort order", () => {
  const drafts = loadModule("src/drafts.ts");
  assert.equal(drafts.createCharacterDraft().sortOrder, 0);
  const base = plain(drafts.createCharacterDraft());
  assert.equal(drafts.readCharacter({ ...base, sortOrder: 7 }).sortOrder, 7);
  assert.equal(drafts.readCharacter({ ...base, sortOrder: "3" }).sortOrder, 3);
  for (const invalid of [-1, 1.5, NaN, "many", null, {}]) assert.equal(drafts.readCharacter({ ...base, sortOrder: invalid }).sortOrder, 0);
  // A released card without the field keeps a deterministic zero rather than failing validation.
  const { sortOrder, ...legacy } = base;
  assert.equal(drafts.readCharacter(legacy).sortOrder, 0);
});

test("card comparator orders by manual position then creation time then identity", () => {
  const drafts = loadModule("src/drafts.ts");
  const draftsCard = (id, sortOrder, createdAt) => ({ ...plain(drafts.createCharacterDraft()), id, sortOrder, createdAt });
  const cards = [draftsCard("c", 1, 5), draftsCard("a", 0, 9), draftsCard("d", 1, 5), draftsCard("b", 0, 3)];
  assert.deepEqual(cards.sort(drafts.compareCardsByOrder).map(value => value.id), ["b", "a", "c", "d"]);
});

test("character.reorder persists an exact manual order that survives a fresh open", async t => {
  const disk = await createDiskHarness(t, { legacyIdentity: "default" }), owner = await open(disk);
  for (const name of ["Alpha", "Bravo", "Charlie"])
    await owner.run(session => session.createCharacter(card(name)));
  const all = plain(await owner.run(session => session.listCharacters())).map(value => value.id);
  assert.equal(all.length, 4);
  const reverse = [...all].reverse();
  const stale = plain(await owner.run(session => session.getCharacter(all[0])));
  const reordered = plain(await owner.run(session => session.reorderCharacters(reverse)));
  assert.deepEqual(reordered.map(value => value.id), reverse);
  assert.deepEqual(reordered.map(value => value.sortOrder), [0, 1, 2, 3]);
  await owner.run(session => session.updateCharacter({ ...stale, name: "Renamed" }));
  const added = await owner.run(session => session.createCharacter(card("New after reorder")));
  reverse.push(added.id);
  // A fresh repository reads the same order from storage, not from insertion or key order.
  const reopened = await open(disk);
  assert.deepEqual(plain(await reopened.run(session => session.listCharacters())).map(value => value.id), reverse);
  assert.deepEqual((plain(await reopened.readSidebarDirectory()).cards).map(value => value.id), reverse);
});

test("character.reorder rejects partial duplicate or unknown identity sets without writing", async t => {
  const disk = await createDiskHarness(t, { legacyIdentity: "default" }), owner = await open(disk);
  const a = await owner.run(session => session.createCharacter(card("A")));
  const b = await owner.run(session => session.createCharacter(card("B")));
  const before = plain(await owner.run(session => session.listCharacters())).map(value => value.id);
  for (const invalid of [[a.id], [a.id, a.id], [a.id, b.id, "unknown"], ["not-an-array"]]) {
    await assert.rejects(() => owner.run(session => session.reorderCharacters(invalid)), /order/i);
  }
  assert.deepEqual(plain(await owner.run(session => session.listCharacters())).map(value => value.id), before);
});

test("character.reorder domain payload validates the identity list", () => {
  const domain = loadModule("src/domain.ts");
  assert.deepEqual(plain(domain.parseDomainPayload("character.reorder", { ids: ["a", "b"] })), { ids: ["a", "b"] });
  for (const invalid of [{}, { ids: "a" }, { ids: [1] }, { ids: [""] }, { ids: ["a"], extra: true }])
    assert.throws(() => domain.parseDomainPayload("character.reorder", invalid));
});
