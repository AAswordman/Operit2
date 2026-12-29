"use strict";

const { test } = require("node:test");
const assert = require("node:assert/strict");
const tools = require("../tools.js");

function setup(t) {
  const pages = new Map();
  let counter = 0, writes = 0, handles = 0;
  global.getChatId = () => "moss-main";
  global.ToolPkg = { getLocalDataDir: () => "device", getSpaceDataDir: () => "space" };
  global.Tools = {
    get Chat() { throw new Error("No history or models"); },
    get Net() { throw new Error("No network"); },
    Storage: { objects: { async open({ path }) {
      handles++;
      return {
        collection(collection) {
          assert.equal(collection, "methods");
          const ref = id => path + "/" + id;
          return {
            get: async id => structuredClone(pages.get(ref(id)) ?? null),
            async put(id, value, { expectedVersion }) {
              if ((pages.get(ref(id))?.version ?? null) !== expectedVersion) throw new Error("concurrent write");
              const version = "r" + ++counter;
              pages.set(ref(id), { value: structuredClone(value), version });
              writes++;
              return { version };
            },
            async remove(id, { expectedVersion }) {
              assert.equal(pages.get(ref(id)).version, expectedVersion);
              pages.delete(ref(id));
              writes++;
            },
          };
        },
        async close() { handles--; },
      };
    } } },
  };
  t.after(() => { assert.equal(handles, 0); delete global.Tools; delete global.ToolPkg; delete global.getChatId; });
  return () => writes;
}

const call = (name, q) => tools[name]({ command: JSON.stringify({ id: "weekly", ...q }) });
const book = q => call("notebook", q);
const init = {
  action: "create", title: "周报",
  methods: [{ id: "甲", label: "快速" }, { id: "乙", label: "出处" }], criteria: ["sources", "numbers"],
};
const add = (v, sample, method, observed) => book({
  action: "record", version: v.version, sample, method, observed, delivered: true, source: sample + "-" + method,
});

test("E01 generating a report is no proof of acceptance; replacement invalidates old feedback", async t => {
  setup(t);
  let v = await book(init);
  const first = await add(v, "W1", "甲", { sources: false });
  assert.equal(first.outcomes[0].delivered, true);
  assert.equal(first.outcomes[0].feedback, null);
  assert.equal(first.choice, null);
  await assert.rejects(add(v, "W1", "乙", {}), /版本/);
  v = await book({ action: "feedback", sample: "W1", method: "甲", version: first.version,
    helpful: false, quote: "甲生成得快，但缺少出处。" });
  assert.equal(v.outcomes[0].feedback.helpful, false);
  assert.equal(v.choice, null);
  v = await add(v, "W1", "甲", { sources: true });
  assert.equal(v.outcomes[0].feedback, null);
  v = await book({ action: "withdraw", sample: "W1", method: "甲", version: v.version });
  assert.equal(v.records, 0);
});

test("E02-E03 topic, storage scope and one-off instructions remain distinct", async t => {
  const writes = setup(t);
  const weekly = await book(init);
  const emergency = await book({ ...init, id: "incident", title: "紧急故障" });
  await book({ action: "choose", method: "乙", quote: "以后周报就按乙", version: weekly.version });
  await book({ action: "choose", method: "甲", quote: "以后紧急故障用甲，先给结论", id: "incident", version: emergency.version });
  const n = writes();
  const once = await call("resolve", { once: "这次只要口头版" });
  assert.equal(once.standing.method, "乙");
  assert.equal(once.saved, false);
  assert.equal((await call("resolve", { id: "incident" })).standing.method, "甲");
  assert.equal((await call("resolve", {})).once, null);
  assert.equal(writes(), n);
  await assert.rejects(call("resolve", { shelf: "space" }), /找不到/);
  await assert.rejects(book({ action: "choose", method: "甲", quote: "这次用甲", version: once.version }), /单次/);
  assert.equal((await call("resolve", {})).standing.method, "乙");
  global.getChatId = () => "ordinary";
  await assert.rejects(call("resolve", {}), /MOSS/);
});

test("E04 score only matched, measured samples and leave the standing decision untouched", async t => {
  const writes = setup(t);
  let v = await book(init);
  for (const [sample, method, observed] of [
    ["W1", "甲", { sources: false, numbers: true }],
    ["W1", "乙", { sources: true, numbers: true }],
    ["W2", "甲", { sources: true }],
    ["W2", "乙", { sources: true, numbers: true }],
    ["W3", "甲", { sources: true, numbers: true }],
    ["W3", "乙", { sources: true, numbers: true }],
    ["W4", "甲", { sources: false, numbers: false }],
  ]) v = await add(v, sample, method, observed);
  const params = { left: "甲", right: "乙", samples: ["W1", "W2", "W3", "W4"], criteria: ["sources", "numbers"] };
  const n = writes();
  const result = await call("compare", params);
  assert.deepEqual(result.stats, { paired: 2, leftWins: 0, rightWins: 1, ties: 1, leftPoints: 3, rightPoints: 4 });
  assert.equal(result.possiblePerSide, 4);
  assert.equal(result.rows[1].missing[0].reason, "unmeasured");
  assert.equal(result.rows[3].missing[0].reason, "no_sample");
  assert.equal((await call("resolve", {})).standing, null);
  assert.equal(writes(), n);
  await assert.rejects(call("compare", { ...params, samples: ["W1", "W1"] }), /不重复/);
  await assert.rejects(call("compare", { ...params, criteria: ["other"] }), /标准/);
  await assert.rejects(add(v, "W1", "乙", { numbers: "true" }), /布尔/);
  v = await book({ action: "pause", version: v.version });
  await assert.rejects(call("compare", params), /暂停/);
  await book({ action: "erase", version: v.version });
  await assert.rejects(call("resolve", {}), /找不到/);
});
