import { channel, natural, record, text, type Command } from "./protocol";

/* METADATA
{
    "api_version": "2.0.0",
  "name": "office",
  "enabled_by_default": true,
  "display_name": {"zh":"Office 文档","en":"Office documents"},
  "description": {"en":"Edit Word, PowerPoint and PDF files directly in the open workspace tab. For Word, use office:list and office:read, then office:script for custom JavaScript edits such as rewriting a section, changing table cells or formatting multiple ranges. The tab updates immediately. Use office:save to persist when requested.","zh":"直接修改工作区标签页中打开的 Word、PowerPoint 和 PDF。编辑 Word 时先调用 office:list 和 office:read，再用 office:script 编写 JavaScript 局部修改脚本，例如重写一节、修改表格单元格或批量设置格式。编辑结果实时显示，按用户要求调用 office:save 保存。"},
  "tools": [
    {"name":"list","description":"List live Office editors and their document ids for this conversation.","parameters":[]},
    {"name":"read","description":"Inspect an open document. Returns its revision. DOCX sections: body (default), selection, headers, images, or image:<entry> (base64 chunks). PPTX sections: body (slides), selection, tools, or shapes:<zero-based slide index>. PDF: body (page count), selection, or page:<one-based page number>. Use offset for pagination.","parameters":[{"name":"id","type":"string","required":true,"description":"Identifier from office:list"},{"name":"section","type":"string","required":false,"description":"Section to read"},{"name":"offset","type":"number","required":false,"description":"Pagination offset"}]},
    {"name":"edit","description":"Apply one structured change directly to the already open Office editor. The change appears on screen immediately and does not save the workspace file. Use this for edits to the open document instead of Python or filesystem tools. Use the exact revision returned by read. DOCX: JSON {op:'replace',expected,text,occurrence?} or {op:'format',expected,occurrence?,bold?,italic?,underline?,align?}; expected is exact source text and occurrence is zero-based for duplicate matches. Apply alignment separately. PDF: JSON {op:'note',page,text,x?,y?} (page is one-based). PPTX: JSON {op:'pptx',name,input} with the schema from read section tools.","parameters":[{"name":"id","type":"string","required":true,"description":"Document identifier"},{"name":"revision","type":"number","required":true,"description":"Exact revision from read"},{"name":"json","type":"string","required":true,"description":"One structured change as JSON"}]},
    {"name":"script","description":"Run async JavaScript against the live DOCX. Every doc method is async. Use `await doc.getText({})` to read, `await doc.query.match({select:{type:'text',pattern:'old',caseSensitive:true},require:'exactlyOne'})` to locate text, and `await doc.replace({target:match.items[0].target,text:'new'},{expectedRevision:match.evaluatedRevision})` to replace it. Check mutation receipts and query again for fresh targets after each edit. Use `doc.create.paragraph`, `doc.format.apply`, `doc.tables.setCellText` and other SuperDoc operations for custom edits. Discover operation IDs with `await doc.capabilities.get()`. Use `await doc.mutations.apply(...)` for atomic mutation plans. Return a short JSON summary. Changes appear live in Word and office:save persists them.","parameters":[{"name":"id","type":"string","required":true,"description":"Document identifier from office:list"},{"name":"revision","type":"number","required":true,"description":"Latest revision from office:read, office:edit or office:script"},{"name":"code","type":"string","required":true,"description":"Async JavaScript body with `doc` bound to the open Word document API"}]},
    {"name":"save","description":"Save current edits back to the original workspace file. Fails if it changed outside the editor.","parameters":[{"name":"id","type":"string","required":true,"description":"Document identifier"},{"name":"revision","type":"number","required":true,"description":"Exact revision from read, edit or script"}]}
  ]
}
*/

function execute(id: string, command: Command): Promise<unknown> {
  return ToolPkg.ipc.call(channel.registry, { kind: "command", chatId: getChatId() || null, id: text(id, "id", 128), command });
}

export function list(): Promise<unknown> {
  return ToolPkg.ipc.call(channel.registry, { kind: "list", chatId: getChatId() || null });
}

export function read(params: { id: string; section?: string; offset?: number }): Promise<unknown> {
  return execute(params.id, { kind: "read", section: text(params.section ?? "body", "section", 240), offset: natural(params.offset ?? 0, "offset") });
}

export function edit(params: { id: string; revision: number; json: string }): Promise<unknown> {
  const change = record(JSON.parse(text(params.json, "change", 48000)));
  return execute(params.id, { kind: "edit", revision: natural(params.revision, "revision"), change });
}

/** Runs a JavaScript body against the currently open live editor. */
export function script(params: { id: string; revision: number; code: string }): Promise<unknown> {
  return execute(params.id, { kind: "script", revision: natural(params.revision, "revision"), script: text(params.code, "script", 48000) });
}

export function save(params: { id: string; revision: number }): Promise<unknown> {
  return execute(params.id, { kind: "save", revision: natural(params.revision, "revision") });
}
