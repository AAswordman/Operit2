"use strict";

const own = (obj, key) => Object.prototype.hasOwnProperty.call(obj, key);
function fields(obj, names) {
  if (!obj || typeof obj !== "object" || Array.isArray(obj) ||
      Object.keys(obj).some(k => !names.includes(k))) throw new Error("出现未声明的字段。");
}
function label(s, limit = 160) {
  if (typeof s !== "string" || !s.trim() || s.length > limit ||
      /[\x00-\x1f<>]|密码|验证码|私钥|api[ _-]?key|password|bearer\s+|access[ _-]?token/i.test(s)) {
    throw new Error("请用简短的普通文字描述，避免敏感字段。");
  }
  return s.trim();
}
function key(s) {
  if (label(s, 48) !== s || !/^[a-zA-Z0-9_\u3400-\u9fff-]+$/.test(s) ||
      ["__proto__", "constructor", "prototype"].includes(s)) throw new Error("请输入有效的编号。");
  return s;
}
function unique(items, max) {
  if (!Array.isArray(items) || !items.length || items.length > max || new Set(items).size !== items.length) {
    throw new Error("请选择明确、不重复的编号。");
  }
  return items.map(key);
}
function flag(v) {
  if (typeof v !== "boolean") throw new Error("交付、评价和测量字段需要布尔值。");
  return v;
}
function create(req) {
  if (!Array.isArray(req.methods) || req.methods.length < 2) throw new Error("请提供至少两种做法。");
  unique(req.methods.map(v => v.id), 8);
  return {
    schema: 1, id: key(req.id), title: label(req.title, 96),
    methods: req.methods.map(v => {
      fields(v, ["id", "label"]);
      return { id: key(v.id), label: label(v.label) };
    }),
    criteria: unique(req.criteria, 12), outcomes: [], choice: null, paused: false,
  };
}
function read(entry, id) {
  if (entry === null || entry.value?.id !== id || entry.value.schema !== 1 ||
      typeof entry.version !== "string") throw new Error("找不到该场景或记录版本不兼容。");
  return entry.value;
}
function method(v, id) {
  if (!v.methods.some(m => m.id === key(id))) throw new Error("这份方法簿没有该做法。");
  return id;
}
function summary(v) {
  return { id: v.id, title: v.title, paused: v.paused, records: v.outcomes.length };
}
function view(v, version, sample) {
  const out = { ...summary(v), version, methods: v.methods, criteria: v.criteria, choice: v.choice };
  if (sample !== undefined) {
    key(sample);
    out.sample = sample;
    out.outcomes = v.outcomes.filter(row => row.sample === sample);
  }
  return out;
}
function change(v, req) {
  const at = Date.now();
  if (req.action === "pause" && !v.paused) { v.paused = true; return; }
  if (req.action === "resume" && v.paused) { v.paused = false; return; }
  if (v.paused || ["pause", "resume"].includes(req.action)) throw new Error("请检查方法簿的暂停状态。");
  const candidate = method(v, req.method);
  if (req.action === "choose") {
    const quote = label(req.quote, 360);
    if (!/(以后|今后|默认|固定|一直|from now on|by default|always)/i.test(quote) ||
        /这次|仅一次|本轮|临时|假如|比如|不要|不想|别用|[?？]|one.off|for now|this time|do not|don't/i.test(quote)) {
      throw new Error("单次要求请使用 resolve 的 once。请提供明确的长期选择。");
    }
    if (!quote.includes(candidate) && !quote.includes(v.methods.find(m => m.id === candidate).label)) {
      throw new Error("请在选择原话中指出具体做法。");
    }
    v.choice = { method: candidate, suppliedQuote: quote, at };
    return;
  }
  const sample = key(req.sample);
  const i = v.outcomes.findIndex(row => row.sample === sample && row.method === candidate);
  if (req.action === "record") {
    fields(req.observed, v.criteria);
    const observed = Object.fromEntries(Object.entries(req.observed).map(([k, val]) => [k, flag(val)]));
    const result = { sample, method: candidate, source: label(req.source, 96),
      delivered: flag(req.delivered), observed, feedback: null, at };
    if (i >= 0) v.outcomes[i] = result;
    else {
      if (v.outcomes.length >= 256) throw new Error("本册已有 256 个样本结果，请另建一册。");
      v.outcomes.push(result);
    }
    return;
  }
  if (i < 0) throw new Error("没有该样本的做法记录。");
  if (req.action === "withdraw") v.outcomes.splice(i, 1);
  else if (req.action === "feedback") {
    v.outcomes[i].feedback = { helpful: flag(req.helpful), suppliedQuote: label(req.quote, 300), at };
  } else throw new Error("未知的修改。");
}

async function plan(pages, req) {
  const map = {
    create: ["title", "methods", "criteria"], read: ["sample"],
    record: ["version", "sample", "method", "delivered", "observed", "source"],
    feedback: ["version", "sample", "method", "helpful", "quote"],
    withdraw: ["version", "sample", "method"], choose: ["version", "method", "quote"],
    pause: ["version"], resume: ["version"], erase: ["version"],
  };
  if (req.action === "list") {
    fields(req, ["action", "after"]);
    const rows = await pages.list(req.after === undefined ? null : key(req.after), 13);
    const items = rows.slice(0, 12).map(row => ({ ...summary(read(row, row.key)), version: row.version }));
    return { items, next: rows.length > 12 ? items[11].id : null };
  }
  if (typeof req.action !== "string" || !own(map, req.action)) throw new Error("未知的方法簿操作。");
  fields(req, ["action", "id", ...map[req.action]]);
  const id = key(req.id);
  if (req.action === "create") {
    const v = create(req);
    const receipt = await pages.put(id, v, { expectedVersion: null });
    return view(v, receipt.version);
  }
  const entry = await pages.get(id);
  const v = read(entry, id);
  if (req.action === "read") return view(v, entry.version, req.sample);
  if (entry.version !== req.version) throw new Error("版本已改变，请重新核对。");
  if (req.action === "erase") {
    await pages.remove(id, { expectedVersion: entry.version });
    return { id, erased: true };
  }
  change(v, req);
  const receipt = await pages.put(id, v, { expectedVersion: entry.version });
  return view(v, receipt.version, req.sample);
}

async function resolve(pages, req) {
  fields(req, ["id", "once"]);
  const entry = await pages.get(key(req.id));
  const v = read(entry, req.id);
  if (v.paused) throw new Error("该场景已暂停。");
  return { id: v.id, version: entry.version, standing: v.choice,
    once: req.once === undefined ? null : label(req.once, 360), saved: false };
}

async function compare(pages, req) {
  fields(req, ["id", "left", "right", "samples", "criteria"]);
  const entry = await pages.get(key(req.id));
  const v = read(entry, req.id);
  if (v.paused) throw new Error("该场景已暂停。");
  const [left, right] = unique([method(v, req.left), method(v, req.right)], 2);
  const criteria = unique(req.criteria, 12);
  if (!criteria.every(k => v.criteria.includes(k))) throw new Error("该场景没有这些标准。");
  const samples = unique(req.samples, 24);
  const stats = { paired: 0, leftWins: 0, rightWins: 0, ties: 0, leftPoints: 0, rightPoints: 0 };
  const rows = [];
  for (const sample of samples) {
    const result = { sample, missing: [] };
    for (const side of ["left", "right"]) {
      const id = side === "left" ? left : right;
      const row = v.outcomes.find(o => o.sample === sample && o.method === id);
      if (!row) { result.missing.push({ method: id, reason: "no_sample" }); continue; }
      const unknown = criteria.filter(k => !own(row.observed, k));
      if (unknown.length) { result.missing.push({ method: id, reason: "unmeasured", fields: unknown }); continue; }
      result[side] = { met: criteria.filter(k => row.observed[k]), source: row.source, delivered: row.delivered,
        userRatedHelpful: row.feedback === null ? null : row.feedback.helpful };
    }
    if (!result.missing.length) {
      const a = result.left.met.length, b = result.right.met.length;
      stats.paired++;
      stats.leftPoints += a;
      stats.rightPoints += b;
      if (a === b) stats.ties++;
      else if (a > b) stats.leftWins++;
      else stats.rightWins++;
    }
    rows.push(result);
  }
  return { id: v.id, version: entry.version, left, right, criteria, rows, stats,
    possiblePerSide: stats.paired * criteria.length, saved: false,
    guidance: "只比较同一编号且两边测量完整的样本。每项满足得一分。交付和评价单列，结果不决定长期选择。" };
}

module.exports = { plan, compare, resolve };
