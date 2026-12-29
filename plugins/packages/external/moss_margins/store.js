"use strict";

// All open handles belong to the authenticated ToolPkg engine. No caller
// can select a path, other owner, collection name or identity.
const ID = /^[a-zA-Z0-9_\u3400-\u9fff-]{1,48}$/;
const SECRET = /(?:密码|私钥|密钥|验证码|助记词|api[ _-]?key|access[ _-]?token|password|bearer\s+|-----BEGIN|<tool|<attachment)/i;

function fields(obj, allowed) {
  if (!obj || typeof obj !== "object" || Array.isArray(obj) ||
      Object.keys(obj).some(k => !allowed.includes(k))) {
    throw new Error("请核对参数。不要传入聊天记录、设备、文件路径或额外字段。");
  }
}

function text(value, max) {
  if (typeof value !== "string" || !value.trim() || value.length > max ||
      /[\x00-\x08\x0b\x0c\x0e-\x1f]/.test(value) || SECRET.test(value)) {
    throw new Error("请提供范围内的普通文字，避免敏感信息。");
  }
  return value.trim();
}

function key(value) {
  if (typeof value !== "string" || !ID.test(value)) throw new Error("请用 1 至 48 个中文、字母、数字、短横线或下划线作为书签或存档编号。");
  return value;
}

function valid(entry, id, domain) {
  const v = entry && entry.value;
  if (!v || v.schema !== 1 || v.domain !== domain || v.id !== id ||
      typeof v.paused !== "boolean" || typeof entry.version !== "string") {
    throw new Error("记录不存在或版本不兼容。请核对编号和存储位置。");
  }
  return v;
}

async function withShelf(domain, params, handler) {
  if (getChatId() !== "moss-main") throw new Error("页边只接受来自 MOSS 主对话的调用。");
  fields(params, ["command"]);
  if (typeof params.command !== "string" || params.command.length > 16000) throw new Error("请提交一条简短的 JSON 操作。");
  const command = JSON.parse(params.command);
  if (!command || Array.isArray(command) || typeof command !== "object") throw new Error("需要 JSON 对象。");
  const { shelf = "device", ...request } = command;
  if (!["device", "space"].includes(shelf)) throw new Error("存储位置仅支持 device 或 space。");
  const root = shelf === "device" ? ToolPkg.getLocalDataDir() : ToolPkg.getSpaceDataDir();
  const db = await Tools.Storage.objects.open({ path: root + "/margins-" + domain + ".sqlite" });
  try {
    const store = db.collection(domain);
    const result = await handler(store, request);
    return { domain, shelf, ...result };
  } finally {
    await db.close();
  }
}

async function record(store, request, domain, actions, handlers) {
  const a = request.action;
  if (typeof a !== "string") throw new Error("请提供一项操作。");
  const allowed = Object.prototype.hasOwnProperty.call(actions, a) ? actions[a] : null;
  if (a === "list") {
    fields(request, ["action", "after"]);
    const after = request.after === undefined ? null : key(request.after);
    const rows = await store.list(after, 13);
    const items = rows.slice(0, 12).map(entry => {
      const value = valid(entry, entry.key, domain);
      return { id: entry.key, version: entry.version, paused: value.paused, ...handlers.label(value) };
    });
    return { items, next: rows.length > 12 ? items[items.length - 1].id : null };
  }
  if (!allowed) throw new Error("未知的存档操作。");
  fields(request, ["action", "id", ...allowed]);
  const id = key(request.id);
  const entry = await store.get(id);
  if (handlers.creates.includes(a)) {
    if (entry !== null) throw new Error("这个编号已存在。请直接读取或另选编号。");
    const draft = await handlers.create(request);
    const value = { schema: 1, domain, id, ...draft };
    const receipt = await store.put(id, value, { expectedVersion: null });
    return { version: receipt.version, ...handlers.view(value) };
  }
  const value = valid(entry, id, domain);
  if (a === "read") return { version: entry.version, ...handlers.view(value) };
  if (a === "export") return { id, version: entry.version, code: handlers.export(value) };
  if (typeof request.version !== "string" || request.version !== entry.version) {
    throw new Error("记录已更新，请重新读取后再决定。");
  }
  const expectedVersion = entry.version;
  if (a === "erase") {
    await store.remove(id, { expectedVersion });
    return { id, erased: true };
  }
  if (a === "pause" && !value.paused) value.paused = true;
  else if (a === "resume" && value.paused) value.paused = false;
  else if (a === "resume" || a === "pause" || value.paused) throw new Error("当前状态不允许这一步，请检查暂停状态。");
  else handlers.change(value, request);
  const receipt = await store.put(id, value, { expectedVersion });
  return { version: receipt.version, ...handlers.view(value) };
}

module.exports = { fields, text, key, valid, withShelf, record };
