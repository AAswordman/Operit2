"use strict";

const { test } = require("node:test");
const assert = require("node:assert/strict");
const tools = require("../tools.js");
const pkg = require("../main.js");

function host(t) {
  let version = 0, opened = 0, closed = 0;
  let device = "desk";
  const records = new Map();
  const requests = [];
  let reply = () => ({ anchor: "守灯人", claim: "他在等潮水。", question: "水面有何变化？" });
  global.getChatId = () => "moss-main";
  global.ToolPkg = { getLocalDataDir: () => device, getSpaceDataDir: () => "space" };
  global.Tools = {
    Chat: {
      async call(options) {
        requests.push(structuredClone(options));
        return { text: JSON.stringify(await reply(options)) };
      },
      get getMessages() { throw new Error("must not read chat"); },
      get getMessagesRange() { throw new Error("must not read chat"); },
    },
    Storage: { objects: { async open({ path }) {
      opened++;
      return {
        collection(name) {
          const id = key => [path, name, key].join("|");
          const get = async key => structuredClone(records.get(id(key)) ?? null);
          return {
            get, getMany: keys => Promise.all(keys.map(get)),
            async list(after, limit) {
              return [...records].filter(([key]) => key.startsWith(id(""))).sort()
                .map(([key, entry]) => ({ key: key.split("|").pop(), ...structuredClone(entry) }))
                .filter(entry => !after || entry.key > after).slice(0, limit);
            },
            async put(key, value, { expectedVersion }) {
              const before = records.get(id(key));
              if ((before?.version ?? null) !== expectedVersion) throw new Error("stale");
              const token = "v" + ++version;
              records.set(id(key), { version: token, value: structuredClone(value) });
              return { version: token };
            },
            async remove(key, { expectedVersion }) {
              assert.equal(records.get(id(key))?.version, expectedVersion);
              records.delete(id(key));
            },
          };
        },
        async close() { closed++; },
      };
    } } },
  };
  t.after(() => {
    assert.equal(opened, closed, "all storage handles close after success and failure");
    delete global.Tools; delete global.ToolPkg; delete global.getChatId;
  });
  return { records, requests, answer: f => { reply = f; }, switchTo: id => { device = id; } };
}

const invoke = (tool, obj) => tools[tool]({ command: JSON.stringify(obj) });
const read = obj => invoke("reading", obj);
const shop = obj => invoke("workshop", obj);
const chapter = { action: "seal", id: "north", title: "北灯", position: "第一章", edition: "v1",
  excerpt: "雾刚刚退去。守灯人拿起一张过期船票，把门留了一条缝。" };

test("only a selected passage reaches the separate reader; it stays sealed until both respond", async t => {
  const h = host(t);
  assert.equal(pkg.registerToolPkg(), true);
  global.getChatId = () => "normal";
  await assert.rejects(read(chapter), /MOSS/);
  global.getChatId = () => "moss-main";
  await assert.rejects(read({ ...chapter, thought: "我先说" }), /额外字段/);
  await assert.rejects(read({ ...chapter, shelf: "other" }), /存储位置/);
  const sealed = await read(chapter);
  assert.equal(h.requests.length, 1);
  assert.deepEqual(JSON.parse(h.requests[0].turns[1].content), { excerpt: chapter.excerpt });
  assert.equal(h.requests[0].turns.length, 2);
  assert.equal(sealed.sealed, true);
  assert.equal(sealed.shelf, "device");
  assert.ok(!JSON.stringify([...h.records.values()]).includes(chapter.excerpt));
  const before = [sealed, await read({ action: "list" }), await read({ action: "read", id: "north" })];
  assert.ok(!JSON.stringify(before).includes("潮水"));
  await assert.rejects(read(chapter), /已存在/);
  assert.equal(h.requests.length, 1);
  const paired = await read({ action: "respond", id: "north", thought: "他在等一个人。", version: sealed.version });
  assert.equal(paired.modelReading.claim, "他在等潮水。");
  assert.equal(paired.submittedReaderView.thought, "他在等一个人。");
  assert.equal(paired.position, chapter.position);
  assert.equal(paired.edition, chapter.edition);
  await assert.rejects(read({ action: "respond", id: "north", thought: "新意见", version: paired.version }), /已展开/);
  await assert.rejects(read({ action: "erase", id: "north", version: sealed.version }), /更新/);
  h.switchTo("phone");
  assert.deepEqual((await read({ action: "list" })).items, []);
  h.switchTo("desk");
  await read({ action: "erase", id: "north", version: paired.version });
  assert.equal(h.records.size, 0);
});

test("fabricated lines, extra fields and a failed model request create no durable reading", async t => {
  const h = host(t);
  h.answer(() => ({ anchor: "没有这段原文", claim: "解释", question: "问题" }));
  await assert.rejects(read(chapter), /短引文/);
  h.answer(() => { throw new Error("offline"); });
  await assert.rejects(read(chapter), /offline/);
  h.answer(() => ({ anchor: "守灯人", claim: "解释", question: "问题", tool: "do-something" }));
  await assert.rejects(read(chapter), /额外字段/);
  assert.equal(h.records.size, 0);
});

test("semantic connections use only named, paired readings and reject a revoked result", async t => {
  const h = host(t);
  const pair = ["north", "south"];
  const ask = () => invoke("echo", { ids: pair, question: "哪里不同？", shelf: "space" });
  const save = {};
  for (const id of [...pair, "elsewhere"]) {
    const v = await read({ ...chapter, id, shelf: "space" });
    if (id === "south") await assert.rejects(ask(), /暂停/);
    save[id] = await read({ action: "respond", id, shelf: "space", thought: "读者看法_" + id, version: v.version });
  }
  h.switchTo("laptop");
  h.answer(options => {
    assert.ok(!JSON.stringify(options).includes("elsewhere"));
    assert.deepEqual(JSON.parse(options.turns[1].content).notes.map(v => v.id), pair);
    return { pair, connection: "两种等待" };
  });
  const found = await ask();
  assert.equal(found.saved, false);
  assert.deepEqual(found.sources.map(v => v.id), pair);
  h.answer(() => ({ pair: ["north", "elsewhere"], connection: "越界" }));
  await assert.rejects(ask(), /超出/);
  h.answer(async () => {
    await read({ action: "pause", id: "north", shelf: "space", version: save.north.version });
    return { pair, connection: "过期" };
  });
  await assert.rejects(ask(), /丢弃/);
  await assert.rejects(ask(), /暂停/);
});

test("fiction is isolated, replayed from valid moves only and never progresses offline", async t => {
  const h = host(t);
  const id = chapter.id;
  const reading = await read(chapter);
  let v = await shop({ action: "open", id });
  const start = v.version;
  assert.equal(v.domain, "fiction");
  await assert.rejects(shop({ action: "play", id, version: v.version, move: "deliver" }), /库存/);
  for (const move of ["promise", "salvage", "repair"]) {
    v = await shop({ action: "play", id, version: v.version, move });
  }
  assert.equal(v.shop.promised, true);
  assert.equal(v.shop.turns, 3);
  await assert.rejects(shop({ action: "pause", id, version: start }), /更新/);
  v = await shop({ action: "pause", id, version: v.version });
  await assert.rejects(shop({ action: "play", id, version: v.version, move: "deliver" }), /暂停/);
  assert.equal((await read({ action: "read", id })).version, reading.version);
  assert.ok(!JSON.stringify(await read({ action: "list" })).includes("promised"));
  const { code } = await shop({ action: "export", id });
  assert.equal(code, "FOG1-psr");
  h.switchTo("server");
  await assert.rejects(shop({ action: "import", id, code: "FOG1-dd" }), /库存/);
  await assert.rejects(shop({ action: "import", id, code: "purchase something" }), /存档/);
  const imported = await shop({ action: "import", id, code });
  assert.equal(imported.paused, true);
  assert.deepEqual(imported.shop, v.shop);
  t.mock.method(Date, "now", () => 2100000000000);
  v = await shop({ action: "resume", id, version: imported.version });
  assert.equal(v.shop.turns, 3);
  for (const move of ["deliver", "salvage", "repair", "beacon"]) {
    assert.ok(v.moves.includes(move));
    v = await shop({ action: "play", id, version: v.version, move });
  }
  assert.equal(v.shop.deliveries, 1);
  assert.equal(v.shop.beacons, 1);
  assert.ok(v.clue.includes("三角形"));
  assert.equal(h.requests.length, 1);
});
