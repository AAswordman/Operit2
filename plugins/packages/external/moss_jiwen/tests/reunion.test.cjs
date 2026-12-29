"use strict";

const assert = require("node:assert/strict");
const test = require("node:test");
const { reunion } = require("../tools.js");
const main = require("../main.js");

const minute = 60_000;
const recent = 1_800_000_000_000;

function host(t, times) {
  const read = t.mock.fn(async (...args) => {
    assert.deepEqual(args, []);
    return times;
  });
  global.getChatId = () => "moss-main";
  global.Tools = { Chat: {
    mossUserTimes: read,
    get getMessages() { throw new Error("transcript access forbidden"); },
    get getMessagesRange() { throw new Error("transcript access forbidden"); },
  } };
  t.after(() => {
    delete global.getChatId;
    delete global.Tools;
  });
  return read;
}

test("no hooks or timers, tool is restricted to the supplied native caller", async t => {
  assert.equal(main.registerToolPkg(), true);
  const spy = host(t, []);
  await assert.rejects(reunion({ chatId: "moss-main" }), /不接受参数/);
  await assert.rejects(reunion({ timestamp: recent }), /不接受参数/);
  for (const chatId of [undefined, "other", "moss-main-other"]) {
    global.getChatId = () => chatId;
    await assert.rejects(reunion(), /只接受/);
  }
  assert.equal(spy.mock.callCount(), 0);
});

test("only a pair of timestamps is accepted, never raw messages", async t => {
  host(t, []);
  assert.equal((await reunion()).status, "insufficient_history");
  for (const result of [{ messages: [] }, [recent, recent - 1, recent - 2], [{ sender: "user" }]]) {
    global.Tools.Chat.mossUserTimes = async () => result;
    await assert.rejects(reunion(), /时间无效/);
  }
});

test("preserves the measured gap and replays Jiwen deterministically for one pair", async t => {
  const messages = [recent];
  host(t, messages);
  assert.equal((await reunion()).status, "insufficient_history");
  for (const [gap, tone] of [
    [21_000, "continue"],
    [300 * minute, "gentle"],
    [540 * minute, "warm"],
    [800 * minute, "reunion"],
    [180 * 1440 * minute, "reunion"],
  ]) {
    messages[1] = recent - gap;
    const result = await reunion({});
    assert.equal(result.status, "ok");
    assert.equal(result.gapMs, gap);
    assert.equal(result.tone, tone);
    assert.ok(Math.abs(result.connection - Math.min(1, gap / minute / 1440)) < 0.00001);
    assert.deepEqual(await reunion(), result);
    assert.deepEqual(Object.keys(result).sort(), ["connection", "gapMs", "guidance", "status", "tone"]);
  }
});

test("inconsistent clocks and unavailable history do not produce a synthetic estimate", async t => {
  const messages = [recent];
  host(t, messages);
  for (const timestamp of [null, 0, recent, recent + 1, Infinity]) {
    messages[1] = timestamp;
    await assert.rejects(reunion(), /时间无效/);
  }
  global.Tools.Chat.mossUserTimes = async () => { throw new Error("access denied"); };
  await assert.rejects(reunion(), /access denied/);
});
