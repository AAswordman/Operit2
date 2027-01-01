import './style.css';
import { Assistant } from './assistant';
import { createIcons, MessageSquareQuote, Save, UsersRound } from 'lucide';
import { maxBytes, type Command, type DocumentInfo, type Reply } from '../src/protocol';
import { base64, type Bytes, type Editor, type EditorOptions } from './editor';
import { mountZoom } from './zoom';

import { collaborate, type SessionHost } from './collaboration';

interface Host extends SessionHost {
  bootstrap(): Promise<{ info: DocumentInfo; identity: string; shared: boolean; locale: string; standalone: boolean; length: number; byteLength: number; chunkSize: number }>;
  editorReady(): Promise<boolean>;
  beginSave(length: number): Promise<boolean>;
  appendSave(chunk: string): Promise<boolean>;
  commitSave(): Promise<boolean>;
  quote(text: string, requestId: string): Promise<unknown>;
  dirty(dirty: boolean): Promise<unknown>;
}

declare global {
  interface Window {
    OfficeHost?: Host;
    OfficeEditor?: { submit(key: string, command: Command): boolean; result(key: string): string };
  }
}

const save = document.querySelector<HTMLButtonElement>('#save')!;
const quote = document.querySelector<HTMLButtonElement>('#quote')!;
const status = document.querySelector<HTMLElement>('#status')!;
const alert = document.querySelector<HTMLElement>('#error')!;
const loading = document.querySelector<HTMLElement>('#loading')!;
const stage = document.querySelector('#stage')!;
const progress = document.querySelector<HTMLProgressElement>('#progress')!;
const amount = document.querySelector('#amount')!;
type Mount = (options: EditorOptions) => Promise<Editor>;
let host: Host;
let editor: Editor;
let room: Awaited<ReturnType<typeof collaborate>> | undefined;
let info: DocumentInfo;
let revision = 0;
let saved = 0;
let saving = false;
let saveError = false;
let running = false;
let quoting = false;
let lastDirty = false;
let quoteNoticeTimer: ReturnType<typeof setTimeout> | undefined;
let chinese = navigator.language.startsWith('zh');
let chunkSize = 0;
let dirtyDelivery: Promise<unknown> = Promise.resolve();
const results = new Map<string, string>();

const phrase = (en: string, zh: string) => chinese ? zh : en;

/** Shows loading stages without covering editor errors. */
function showError(error: unknown) {
  saveError = false;
  loading.hidden = true;
  alert.hidden = false;
  alert.textContent = error instanceof Error ? error.message : String(error);
}

/** Updates document state without reflowing the UI for each keystroke. */
function sync() {
  const dirty = revision !== saved;
  if (saveError && (!dirty || saving)) {
    alert.hidden = true;
    saveError = false;
  }
  const label = saving ? phrase('Saving…', '保存中…')
    : quoteNoticeTimer !== undefined ? phrase('No text selected', '未选中文本')
    : dirty ? phrase('Unsaved', '未保存') : phrase('Saved', '已保存');
  if (status.textContent !== label) {
    status.title = status.textContent = label;
    status.classList.toggle('notice', saving || quoteNoticeTimer !== undefined);
    document.body.dataset.state = saving ? 'saving' : dirty ? 'dirty' : 'clean';
  }
  save.disabled = !editor || saving || running || !dirty;
  quote.disabled = !editor || quoting;
  if (dirty !== lastDirty) {
    lastDirty = dirty;
    dirtyDelivery = dirtyDelivery.then(() => host.dirty(dirty)).catch(showError);
  }
}

/** Advances the revision for editing and tool conflict checks. */
function changed() {
  revision++;
  sync();
}

/** Exports one revision in bounded pieces. */
async function saveBytes(getBytes: () => Promise<Bytes>) {
  if (saving) throw new Error(phrase('A save is already running', '正在保存'));
  const version = revision;
  saving = true;
  sync();
  try {
    const bytes = await getBytes();
    if (!bytes.length || bytes.length > maxBytes) throw new Error(phrase('File is empty or exceeds the 256 MiB save limit', '文件为空或超过 256 MiB 保存限制'));
    if (revision !== version) throw new Error(phrase('The file changed while preparing the save. Try again.', '生成保存内容时文档发生了变化，请重试。'));
    /** Streams one immutable snapshot through the existing storage bridge. */
    async function write() {
      if (revision !== version) throw new Error(phrase('Document changed. Retry saving.', '文档已变化，请重新保存。'));
      const bytesPerChunk = Math.floor(chunkSize / 4) * 3;
      await host.beginSave(Math.ceil(bytes.length / 3) * 4);
      for (let offset = 0; offset < bytes.length; offset += bytesPerChunk) {
        const end = Math.min(offset + bytesPerChunk, bytes.length);
        await host.appendSave(base64(bytes.subarray(offset, end)));
        if (bytes.length > bytesPerChunk) status.textContent = `${phrase('Saving', '保存中')} ${Math.floor(end / bytes.length * 100)}%`;
      }
      return host.commitSave();
    }
    if (!await (room ? room.save(bytes, write) : write())) return;
    saved = version;
  } catch (error) {
    showError(error);
    saveError = true;
    throw error;
  } finally {
    saving = false;
    sync();
    await dirtyDelivery;
  }
}

/** Dispatches operations to the selected format adapter. */
async function execute(command: Command) {
  /** Checks the live revision before an operation touches the working copy. */
  const assertRevision = (expected = 'revision' in command ? command.revision : undefined) => {
    if (revision !== expected) throw new Error(`Stale document revision (current: ${revision}). Read the document again.`);
  };
  const version = revision;
  switch (command.kind) {
    case 'read': {
      const data = await editor.read(command.section ?? 'body', command.offset ?? 0);
      if (version !== revision) throw new Error('Document changed while reading; retry');
      return { id: info.id, format: info.format, revision, dirty: revision !== saved, data };
    }
    case 'replaceSelection': {
      if (!editor.replaceSelection) throw new Error('Selection replacement requires an open Word document');
      const data = await editor.replaceSelection(command.selection, command.text);
      return { id: info.id, revision, dirty: revision !== saved, data };
    }
    case 'edit': {
      if (!command.change) throw new Error('Missing edit');
      assertRevision();
      const data = await editor.edit(command.change, assertRevision);
      if (revision === version) changed();
      return { id: info.id, revision, dirty: revision !== saved, data };
    }
    case 'script': {
      if (!editor.script) throw new Error('Scripts are supported in Word documents (.docx)');
      if (!command.script) throw new Error('Missing script');
      assertRevision();
      let scriptRevision = version;
      const data = await editor.script(command.script, operation => {
        assertRevision(scriptRevision);
        try {
          return operation();
        } finally {
          scriptRevision = revision;
        }
      });
      assertRevision(scriptRevision);
      return { id: info.id, revision, dirty: revision !== saved, data };
    }
    case 'save':
      assertRevision();
      if (revision !== saved) await saveBytes(() => editor.snapshot());
      return { id: info.id, revision, dirty: revision !== saved };
  }
}

/** Formats sizes consistently on wide and narrow headers. */
function sizeOf(n: number) {
  return n < 1048576 ? `${Math.ceil(n / 1024)} KiB` : `${(n / 1048576).toFixed(1)} MiB`;
}

/** Loads one format bundle and decodes aligned ranges directly into the editor's input buffer. */
async function bootstrap(mount: Mount) {
  // The native bridge may arrive after document-start injection on some WebViews.
  for (let i = 0; !window.OfficeHost && i < 200; i++) await new Promise(resolve => setTimeout(resolve, 50));
  if (!window.OfficeHost) throw new Error('Office bridge unavailable');
  host = window.OfficeHost;
  stage.textContent = phrase('Opening document…', '正在打开文档…');
  const init = await host.bootstrap();
  info = init.info;
  chunkSize = init.chunkSize;
  chinese = init.locale.startsWith('zh');
  document.documentElement.lang = chinese ? 'zh' : 'en';
  document.body.dataset.format = info.format;
  document.title = info.name;
  if (init.standalone) quote.remove();
  const saveLabel = info.saveAs ? phrase('Save as…', '另存为…') : phrase('Save', '保存');
  for (const [button, label] of [[save, saveLabel], [quote, phrase('Quote selection in chat', '引用选区到聊天')]] as const) {
    button.title = label;
    button.setAttribute('aria-label', label);
  }
  createIcons({ icons: { Save, MessageSquareQuote, UsersRound } });
  stage.textContent = phrase('Reading document', '正在读取文档');
  status.textContent = phrase('Opening…', '正在打开…');
  const bytes = new Uint8Array(init.byteLength);
  let decodedLength = 0;
  let lastPaint = performance.now();
  for (let offset = 0; offset < init.length; offset += chunkSize) {
    const part = atob(await host.readPart(offset));
    if (decodedLength + part.length > bytes.length) throw new Error('The document transfer exceeded its declared length');
    for (let index = 0; index < part.length; index++) bytes[decodedLength++] = part.charCodeAt(index);
    if (performance.now() - lastPaint > 50 || decodedLength === bytes.length) {
      progress.value = decodedLength / bytes.length;
      amount.textContent = `${sizeOf(decodedLength)} / ${sizeOf(bytes.length)} · ${Math.floor(progress.value * 100)}%`;
      lastPaint = performance.now();
    }
  }
  if (decodedLength !== bytes.length) throw new Error('The document transfer ended at an invalid base64 boundary');
  progress.removeAttribute('value');
  const assistant = new Assistant();
  window.addEventListener('resize', assistant.refresh);
  document.addEventListener('scroll', assistant.refresh, true);
  if (init.shared) {
    stage.textContent = phrase('Checking shared edits…', '正在同步协作内容…');
    room = await collaborate(host, info, init.identity, bytes, chunkSize, assistant, () => revision !== saved,
      () => { saved = revision; sync(); }, showError);
  }
  stage.textContent = phrase('Preparing pages…', '正在排版…');
  amount.textContent = info.name;
  await new Promise(resolve => requestAnimationFrame(() => setTimeout(resolve, 0)));
  editor = await mount({ assistant, bytes: room ? room.bytes : bytes, collaboration: room?.options, info, chinese, root: document.querySelector('#editor')!, toolbar: document.querySelector('#toolbar')!,
    actions: document.querySelector('#actions')!, changed,
    saveBytes: data => saveBytes(() => Promise.resolve(data)) });
  if (room?.unsaved) changed();
  await room?.ready(editor);
  if (editor.zoom) mountZoom(document.querySelector('#editor')!, editor.zoom, info.format !== 'pdf');
  window.OfficeEditor = {
    submit(key, command) {
      if (running || saving) return false;
      running = true;
      sync();
      void execute(command).then(value => JSON.stringify({ ok: true, value } satisfies Reply))
        .catch(error => JSON.stringify({ ok: false, error: error instanceof Error ? error.message : String(error) } satisfies Reply))
        .then(reply => { results.clear(); results.set(key, reply); })
        .finally(() => { running = false; sync(); });
      return true;
    },
    result(key) {
      const value = results.get(key) || '';
      results.delete(key);
      return value;
    },
  };
  await host.editorReady();
  loading.hidden = true;
  quote.disabled = false;
  sync();
}

// Preserve the editor's selection while interacting with the outer toolbar.
quote.addEventListener('pointerdown', event => event.preventDefault());
quote.addEventListener('click', () => {
  if (!editor || quoting) return;
  quoting = true;
  sync();
  void editor.selection().then(value => {
    const snippet = value.slice(0, 12000);
    clearTimeout(quoteNoticeTimer);
    quoteNoticeTimer = undefined;
    if (!snippet.trim()) {
      quoteNoticeTimer = setTimeout(() => { quoteNoticeTimer = undefined; sync(); }, 3000);
      sync();
      return;
    }
    sync();
    return host.quote(snippet, crypto.randomUUID());
  }).catch(showError).finally(() => { quoting = false; sync(); });
});
save.addEventListener('click', () => {
  // saveBytes reports the same failure to users and chat callers.
  void saveBytes(() => editor.snapshot()).catch(() => {});
});
document.addEventListener('keydown', event => {
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 's' && info?.format !== 'pptx') {
    event.preventDefault();
    if (!save.disabled) save.click();
  }
});
/** Starts only the adapter selected by the plugin at open time. */
export function start(mount: Mount) {
  void bootstrap(mount).catch(async error => {
    await room?.close().catch(showError);
    showError(error);
  });
}
