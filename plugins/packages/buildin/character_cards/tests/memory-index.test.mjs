import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import { createDiskHarness } from "./disk-files.mjs";
import { loadModule } from "./runtime.mjs";

test("cold memory index accepts SDK bigint validity flags and rejects stale text", async t => {
  const disk = await createDiskHarness(t);
  const { MemoryIndex } = loadModule("src/search/state.ts", disk.globals);
  const db = new DatabaseSync(":memory:");
  t.after(() => db.close());
  db.exec("CREATE TABLE plugin_objects(collection TEXT, key TEXT, version TEXT, value TEXT)");
  const embedding = { space: "test", text: "original", vector: [1, 0] };
  for (const [id, content] of [["1", "original"], ["2", "changed"]]) {
    const record = { id, uuid: `uuid-${id}`, title: `title-${id}`, content, folderPath: null, createdAt: 1 };
    db.prepare("INSERT INTO plugin_objects VALUES ('memories', ?, '1', ?)").run(`owner/${id}`, JSON.stringify({ record, embedding }));
  }
  const index = new MemoryIndex({
    async changes() { return { cursor: "0", changes: [], hasMore: false, reset: false }; },
    async query(sql, params) {
      const statement = db.prepare(sql);
      statement.setReadBigInts(true); // Match the plugin SDK's SQL integer decoding.
      return statement.all(...params);
    },
  }, "owner");
  t.after(() => index.close());
  assert.equal(await index.refresh(), true);
  const scope = id => ({ ids: new Set([id]), restricted: true });
  assert.doesNotThrow(() => index.validate(embedding, scope("1")));
  assert.throws(() => index.validate(embedding, scope("2")), /incomplete or stale/u);
});
