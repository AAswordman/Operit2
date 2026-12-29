/* METADATA
{
  "api_version": "2.0.1",
  "name": "moss_jiwen",
  "display_name": { "zh": "积温 · MOSS 重逢", "en": "Jiwen · MOSS Reunion" },
  "description": {
    "zh": "仅限 MOSS 主对话。用户希望回顾两次发言的间隔或重逢语气时使用，普通任务无需调用。",
    "en": "For MOSS only. Use on request for time apart and reunion tone, outside routine tasks."
  },
  "category": "Life",
  "enabled_by_default": true,
  "tools": [{
    "name": "reunion",
    "display": {"label":{"zh":"查看重逢状态","en":"Check reunion state"},"icon":"time"},
    "description": {
      "zh": "从当前 MOSS 主对话最近两条用户消息的时间推算积温状态。只给当前回复建议，不推断用户感受、发送消息或创建任务。不要在同一轮重复调用。",
      "en": "Estimate Jiwen state from the last two user timestamps in MOSS. Advice for this reply only. Does not infer user feelings, send messages or schedule tasks. Use at most once per turn."
    },
    "parameters": []
  }]
}
*/
"use strict";

const { createJiwen } = require("./vendor/jiwen.js");
const MOSS = "moss-main";
const MINUTE = 60_000;
const DAY_MINUTES = 1_440;

// Only the two original clock readings determine the state. Repeated calls and
// multiple devices seeing the same pair cannot accumulate extra ticks.
async function reunion(params = {}) {
  if (getChatId() !== MOSS) throw new Error("积温只接受来自 MOSS 主对话的调用。");
  if (params === null || typeof params !== "object" || Array.isArray(params) || Object.keys(params).length) {
    throw new Error("积温不接受参数，发言时间由 MOSS 对话提供。");
  }
  const times = await Tools.Chat.mossUserTimes();
  if (!Array.isArray(times) || times.length > 2 ||
      times.some(at => !Number.isSafeInteger(at) || at <= 0) ||
      (times.length === 2 && times[0] <= times[1])) {
    throw new Error("MOSS 发言时间无效或顺序异常，无法计算间隔。");
  }
  if (times.length < 2) {
    return { status: "insufficient_history", guidance: "当前有效时间范围内不足两次用户发言，不推测离开时长。" };
  }
  const gapMs = times[0] - times[1];
  // Jiwen 0.4 caps tick() at 60 minutes. Neutral axes and a linear rate
  // reach a stable endpoint at one day. Preserve the real gap separately.
  const engine = createJiwen({
    onLoad: async () => ({ connection: 0, pride: 0, valence: 0, arousal: 0, immersion: 0 }),
    getLastMessage: () => ({ timestamp: times[1] }),
    connectionRateFn: () => 1 / DAY_MINUTES,
    onLog: () => {},
  });
  let remaining = Math.min(gapMs / MINUTE, DAY_MINUTES);
  let signals = [];
  while (remaining > 0) {
    const minutes = Math.min(60, remaining);
    signals = await engine.tick(minutes);
    remaining -= minutes;
  }
  const { connection } = await engine.getState();
  const contact = signals.find(signal => signal.action === "contact");
  const observation = signals.some(signal => signal.action === "observation");
  const tone = contact ? (contact.forced ? "reunion" : "warm") : observation ? "gentle" : "continue";
  const guidance = {
    continue: "自然接着当前话题，直接回应。",
    gentle: "如果正在闲聊，可以用一句轻松的过渡接回话题。",
    warm: "如果用户愿意聊近况，可以简短问候，留出选择话题的余地。",
    reunion: "如果场合合适，可以简短欢迎回来。尊重眼下的请求，不追问去向或暗示一直在等待。",
  }[tone];
  return { status: "ok", gapMs, connection: Number(connection.toFixed(5)), tone, guidance };
}

exports.reunion = reunion;
