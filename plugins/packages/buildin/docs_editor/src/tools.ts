import { channel, natural, record, text, type Command } from "./protocol";

/* METADATA
{
    "api_version": "2.0.0",
  "name": "office",
  "enabled_by_default": true,
  "display_name": {"zh":"Office 文档","en":"Office documents"},
  "description": {"en":"Collaborate in Word, PowerPoint and PDF tabs open in this chat. Use office:read (section selection for highlighted text), then office:replace for Word text or office:edit for formatting, slides and PDF notes. Use office:list to find IDs. Edits appear live. Keep the file off the command line and save only on request.","zh":"与用户协作编辑本对话中打开的 Word、PowerPoint 和 PDF。用 office:read 读取原文或选区，再用 office:replace 就地改写 Word 文字，office:edit 调整格式、编辑幻灯片或添加 PDF 批注。可用 office:list 查文档 ID。改动实时可见，请勿用命令行或文件工具改写打开的文件。仅按要求保存。"},
  "tools": [
    {"name":"list","description":"List live Office editors and their document ids for this conversation.","parameters":[]},
    {"name":"read","description":"Inspect an open document. Returns its revision. DOCX sections: body (default), selection (returns data.text and a data.selection token for office:replace), headers, images, or image:<entry> (base64 chunks). PPTX sections: body (slides), selection, tools, or shapes:<zero-based slide index>. PDF: body (page count), selection, or page:<one-based page number>. Use offset for pagination.","parameters":[{"name":"id","type":"string","required":true,"description":"Open document ID from chat context or office:list"},{"name":"section","type":"string","required":false,"description":"Section to read"},{"name":"offset","type":"number","required":false,"description":"Pagination offset"}]},
    {"name":"replace","description":"Replace Word text in the live tab as an AI collaborator. For a highlighted passage, pass the selection token from office:read and the new text. For other text, pass expected and revision from office:read. Edits stay unsaved. On conflict read again.","parameters":[{"name":"id","type":"string","required":true,"description":"Open Word document ID"},{"name":"text","type":"string","required":true,"description":"New text"},{"name":"selection","type":"string","required":false,"description":"data.selection token from reading section selection"},{"name":"expected","type":"string","required":false,"description":"Exact unique source text when no selection token is supplied"},{"name":"revision","type":"number","required":false,"description":"Required with expected"}]},
    {"name":"edit","description":"Apply one structured change directly to the already open Office editor. The change appears on screen immediately and does not save the file. Use this for edits to the open document instead of Python or filesystem tools. Use the exact revision returned by read. DOCX: JSON {op:'replace',expected,text,occurrence?} or {op:'format',expected,occurrence?,bold?,italic?,underline?,align?}; expected is exact source text and occurrence is zero-based for duplicate matches. Apply alignment separately. PDF: JSON {op:'note',page,text,x?,y?} (page is one-based). PPTX: JSON {op:'pptx',name,input} with the schema from read section tools.","parameters":[{"name":"id","type":"string","required":true,"description":"Document identifier"},{"name":"revision","type":"number","required":true,"description":"Exact revision from read"},{"name":"json","type":"string","required":true,"description":"One structured change as JSON"}]},
    {"name":"script","description":"For complex Word changes beyond office:replace and office:edit, run async JavaScript inside the open DOCX editor. Every doc method is async. Use `await doc.getText({})` to read, `await doc.query.match({select:{type:'text',pattern:'old',caseSensitive:true},require:'exactlyOne'})` to locate text, and `await doc.replace({target:match.items[0].target,text:'new'},{expectedRevision:match.evaluatedRevision})` to replace it. Check mutation receipts and query again for fresh targets after each edit. Use `doc.create.paragraph`, `doc.format.apply`, `doc.tables.setCellText` and other SuperDoc operations for custom edits. Discover operation IDs with `await doc.capabilities.get()`. Use `await doc.mutations.apply(...)` for atomic mutation plans. Return a short JSON summary. Changes appear live in Word and office:save persists them.","parameters":[{"name":"id","type":"string","required":true,"description":"Document identifier from office:list"},{"name":"revision","type":"number","required":true,"description":"Latest revision from office:read, office:edit or office:script"},{"name":"code","type":"string","required":true,"description":"Async JavaScript body with `doc` bound to the open Word document API"}]},
    {"name":"save","description":"Save edits on the device that owns the file. Fails on external changes. System picker imports prompt for a save destination.","parameters":[{"name":"id","type":"string","required":true,"description":"Document identifier"},{"name":"revision","type":"number","required":true,"description":"Exact revision from read, replace, edit or script"}]}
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

/** Uses a tracked selection or an exact, revision-checked match in the live Word document. */
export function replace(params: { id: string; text: string; selection?: string; expected?: string; revision?: number }): Promise<unknown> {
  const replacement = text(params.text, "replacement");
  if (params.selection !== undefined) {
    if (params.expected !== undefined) throw new Error("Specify selection or expected, not both");
    return execute(params.id, { kind: "replaceSelection", selection: text(params.selection, "selection", 64), text: replacement });
  }
  const change = { op: "replace", expected: text(params.expected, "expected", 4000), text: replacement };
  return execute(params.id, { kind: "edit", revision: natural(params.revision, "revision"), change });
}

/** Applies one format-specific operation to the live editor. */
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
