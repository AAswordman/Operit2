import { SuperDoc } from 'superdoc';
import 'superdoc/style.css';
import { strFromU8, unzipSync } from 'fflate';
import { mimeTypes, natural, text } from '../src/protocol';
import { base64, pageText, type Editor, type EditorOptions, type ZoomFocus } from './editor';
import { runDocumentScript } from './document-script';

const imageEntry = /^word\/media\/[^/]+$/;
const headerEntry = /^word\/(header|footer)\d+\.xml$/;
const w = 'http://schemas.openxmlformats.org/wordprocessingml/2006/main';

/** Deliver a touch to SuperDoc only once it is a tap. Its pointerdown captures the pointer and focuses the hidden IME. */
function mountTouchEditing(viewport: HTMLElement) {
  let tap: PointerEvent | undefined;
  viewport.addEventListener('pointerdown', event => {
    if (event.pointerType !== 'touch' || !event.isTrusted) return;
    event.stopImmediatePropagation();
    event.preventDefault();
    tap = event.isPrimary ? event : undefined;
  }, true);
  /** A drag remains a drag even when the finger returns to the starting position. */
  function moved(event: PointerEvent, start: PointerEvent) {
    return Math.hypot(event.clientX - start.clientX, event.clientY - start.clientY) > 8;
  }
  viewport.addEventListener('pointermove', event => {
    if (event.pointerType !== 'touch') return;
    event.stopImmediatePropagation();
    if (tap && moved(event, tap)) tap = undefined;
  }, true);
  viewport.addEventListener('pointercancel', () => { tap = undefined; }, true);
  viewport.addEventListener('pointerup', event => {
    if (event.pointerType !== 'touch') return;
    const start = tap;
    tap = undefined;
    if (!start || start.pointerId !== event.pointerId || moved(event, start)) {
      event.stopImmediatePropagation();
      return;
    }
    // The pointer is still active during pointerup, so the editor can complete its normal down/up pair.
    start.target!.dispatchEvent(new PointerEvent('pointerdown', start));
  }, true);
}

/** Mounts the paginated Word editor and exposes view and editing controls. */
export async function mountDocx(options: EditorOptions): Promise<Editor> {
  options.toolbar.parentElement!.hidden = false;
  const { assistant, collaboration: room } = options;
  let marked: { from: number; to: number } | undefined;
  const listeners = new Set<(...args: unknown[]) => void>();
  const shared = room && { ydoc: room.ydoc, provider: {
    ...room.provider,
    /** Reports the already integrated snapshot to the document and comment bindings. */
    on(event: string, listener: (...args: unknown[]) => void) {
      if (event !== 'synced' && event !== 'sync') return;
      listeners.add(listener);
      queueMicrotask(() => { if (listeners.delete(listener)) listener(true); });
    },
    /** Cancels a deferred sync notification when SuperDoc detaches. */
    off(_event: string, listener: (...args: unknown[]) => void) { listeners.delete(listener); },
  } };
  let attached = room?.joining;
  let live = false;
  let instance!: SuperDoc;
  await new Promise<void>((resolve, reject) => {
    instance = new SuperDoc({
      selector: options.root,
      documents: [{ id: options.info.id, type: mimeTypes.docx, data: new File([options.bytes], options.info.name, { type: mimeTypes.docx }) }],
      documentMode: 'editing', contained: true, telemetry: { enabled: false },
      zoom: { mode: 'fit-width', fitWidth: { min: 10, max: 100, padding: 26 } },
      user: room ? room.user : { name: 'Operit', email: 'workspace@operit.local' },
      modules: { collaboration: attached ? shared : undefined, toolbar: { selector: '#toolbar', responsiveToContainer: true } },
      onReady: () => resolve(),
      /** Derives the range from the transaction applied on this replica, including merged Yjs edits. */
      onTransaction: ({ transaction, surface }) => {
        if (!live || !transaction.docChanged || surface !== 'body') return;
        if (assistant.author) {
          const before = transaction.before.content, after = transaction.doc.content;
          const start = before.findDiffStart(after), end = before.findDiffEnd(after);
          if (start == null || !end) return;
          marked = { from: start, to: Math.max(start, end.b + Math.max(0, start - end.a)) };
          assistant.show(assistant.author, markedRects, () => {
            if (marked) void presentation.scrollToPositionAsync(marked.from, { block: 'center', suppressSelectionSyncScroll: true });
          });
        } else if (marked) {
          const from = transaction.mapping.mapResult(marked.from, 1);
          const to = transaction.mapping.mapResult(marked.to, -1);
          if (from.deleted || to.deleted || from.pos > to.pos) {
            marked = undefined;
            assistant.clear();
          } else marked = { from: from.pos, to: to.pos };
        }
      },
      onEditorUpdate: () => { if (live) options.changed(); },
      onException: event => { if (!live) reject(event.error ?? new Error('DOCX failed to open')); },
    });
  });
  live = true;
  const api = () => {
    const doc = instance.activeEditor?.doc;
    if (!doc) throw new Error('DOCX editing surface is unavailable');
    return doc;
  };
  const snapshot = async () => new Uint8Array(await (await instance.export({ triggerDownload: false })).arrayBuffer());
  const body = instance.activeEditor!;
  // SuperDoc 1.47 releases bookmarks through a detached dispatch callback.
  body.dispatch = body.dispatch.bind(body);
  const presentation = body.presentationEditor!;
  presentation.on('layoutUpdated', assistant.refresh);
  presentation.on('zoomChange', assistant.refresh);
  const viewport = options.root.querySelector<HTMLElement>('.presentation-editor__viewport')!;
  mountTouchEditing(viewport);

  /** Places SuperDoc's editor-relative page coordinates inside the centered viewport. */
  function markedRects() {
    if (!marked) return [];
    const bounds = viewport.getBoundingClientRect();
    return presentation.getBodyRangeRects(marked.from, marked.to, presentation.element).map(rect => ({
      left: bounds.left + rect.left, top: bounds.top + rect.top, width: rect.width, height: rect.height,
    }));
  }

  let settleFrame: number | undefined;

  /** Stops correcting the zoom point as soon as another gesture takes ownership. */
  function clearAnchor() {
    if (settleFrame !== undefined) cancelAnimationFrame(settleFrame);
    settleFrame = undefined;
  }
  for (const event of ['pointerdown', 'keydown', 'wheel']) {
    document.addEventListener(event, clearAnchor, { capture: true, passive: true });
  }

  /** Keep the original document point under the moving pinch center while SuperDoc updates its caret. */
  function setZoom(percent: number, focus?: ZoomFocus) {
    clearAnchor();
    const previous = presentation.zoom;
    if (percent !== instance.getZoom()) instance.setZoom(percent);
    if (!focus) return;
    const { x, y, origin, bounds } = focus;
    const pageX = (origin.x - bounds.left) / previous;
    const pageY = (origin.y - bounds.top) / previous;
    /** Correct the layout once after zoom, then once after the editor's scheduled selection scroll. */
    function restore() {
      const rect = viewport.getBoundingClientRect();
      options.root.scrollBy(pageX * presentation.zoom + rect.left - x, pageY * presentation.zoom + rect.top - y);
    }
    queueMicrotask(() => {
      restore();
      settleFrame = requestAnimationFrame(() => {
        settleFrame = undefined;
        restore();
      });
    });
  }

  /** Restores automatic width fitting and releases the previous zoom anchor. */
  function fitWidth() {
    clearAnchor();
    instance.setZoomMode('fit-width');
  }
  type Handle = ReturnType<typeof presentation.captureCurrentSelectionHandle>;
  let tracked: { handle: Handle; token: string; preview: string; revision: string } | undefined;

  /** Expires the previous selection whenever the model reads a fresh one. */
  function releaseSelection() {
    if (tracked) presentation.releaseSelectionHandle(tracked.handle);
    tracked = undefined;
  }

  /** Captures a mapped bookmark so later typing or cursor movement cannot retarget the request. */
  function readSelection(offset: number) {
    releaseSelection();
    const current = api().selection.current({ includeText: true });
    const page = pageText(current.text ?? '', offset);
    if (current.empty || !page.text.trim() || offset || page.nextOffset !== null) return page;
    if (presentation.getActiveEditor() !== body) return page;
    const handle = presentation.captureCurrentSelectionHandle();
    const range = presentation.resolveSelectionHandle(handle)?.range;
    if (!range?.handle.coversFullTarget || !handle.wasNonEmpty || handle.surface !== 'body') {
      presentation.releaseSelectionHandle(handle);
      return page;
    }
    const token = crypto.randomUUID();
    tracked = { handle, token, preview: range.preview.text, revision: range.evaluatedRevision };
    return { ...page, selection: token };
  }

  /** Rejects failed SuperDoc mutation receipts before reporting the edit to chat. */
  function checked(receipt: unknown) {
    if (receipt && typeof receipt === 'object' && 'success' in receipt && receipt.success === false) throw new Error(`DOCX edit rejected: ${JSON.stringify(receipt)}`);
    return receipt;
  }

  /** Reads the user's selection for the quote button without expiring the pending tool target. */
  async function selection() {
    return (await api().selection.current({ includeText: true })).text ?? '';
  }
  return {
    /** Seeds exactly once from the live document, including unsaved edits. */
    async share() {
      if (!shared || attached) return;
      live = false;
      try {
        await instance.upgradeToCollaboration(shared);
        attached = true;
      } finally { live = true; }
    },
    zoom: {
      surface: () => viewport,
      get: () => instance.getZoom(),
      set: setZoom,
      fit: fitWidth,
    },
    selection, snapshot,
    async read(section, offset) {
      if (section === 'body') return pageText(await api().getText({}), offset);
      if (section === 'selection') return readSelection(offset);
      if (section === 'headers') {
        const parts = unzipSync(await snapshot(), { filter: file => headerEntry.test(file.name) && file.originalSize <= 2 * 1024 * 1024 });
        const value = Object.entries(parts).map(([entry, bytes]) => {
          const xml = new DOMParser().parseFromString(strFromU8(bytes), 'application/xml');
          const paragraphs = Array.from(xml.getElementsByTagNameNS(w, 'p'));
          return `${entry}\n${paragraphs.map(p => Array.from(p.getElementsByTagNameNS(w, 't'), node => node.textContent).join('')).join('\n')}`;
        }).join('\n\n');
        return pageText(value, offset);
      }
      if (section === 'images') {
        const images: { entry: string; bytes: number }[] = [];
        unzipSync(await snapshot(), { filter: file => {
          if (imageEntry.test(file.name)) images.push({ entry: file.name, bytes: file.originalSize });
          return false;
        } });
        return { images: images.slice(offset, offset + 50), nextOffset: offset + 50 < images.length ? offset + 50 : null };
      }
      if (section.startsWith('image:')) {
        const entry = section.slice(6);
        if (!imageEntry.test(entry)) throw new Error('Invalid embedded image entry');
        const image = unzipSync(await snapshot(), { filter: file => file.name === entry && file.originalSize <= 8 * 1024 * 1024 })[entry];
        if (!image) throw new Error('Image does not exist or exceeds 8 MiB');
        return { entry, encoding: 'base64', ...pageText(base64(new Uint8Array(image)), offset, 8000) };
      }
      throw new Error(`Unknown DOCX section: ${section}`);
    },
    /** Resolves the original selection and checks its current contents before applying the edit. */
    async replaceSelection(token, replacement) {
      if (!tracked || tracked.token !== token) throw new Error('Stale selection. Read section selection again.');
      try {
        const context = presentation.resolveSelectionHandle(tracked.handle);
        if (!context || !context.range.handle.coversFullTarget || context.range.preview.text !== tracked.preview ||
            (context.range.preview.truncated && context.range.evaluatedRevision !== tracked.revision)) {
          throw new Error('Selected text changed. Read section selection again.');
        }
        const { target, evaluatedRevision } = context.range;
        return checked(assistant.run(() => context.doc.replace({ target, text: replacement }, { expectedRevision: evaluatedRevision })));
      } finally { releaseSelection(); }
    },
    async edit(change, assertRevision) {
      const doc = api();
      const expected = text(change.expected, 'expected text', 4000);
      if (!expected.trim()) throw new Error('Provide nonblank exact source text');
      const match = await doc.query.match({ select: { type: 'text', pattern: expected, caseSensitive: true }, limit: 2 });
      const index = change.occurrence === undefined ? undefined : natural(change.occurrence, 'occurrence');
      if (!match.total) throw new Error('Source text not found');
      if (index === undefined && match.total !== 1) throw new Error('Source text is ambiguous; specify a zero-based occurrence');
      const item = (index === undefined || index < 2) ? match.items[index ?? 0] :
        (await doc.query.match({ select: { type: 'text', pattern: expected, caseSensitive: true }, limit: 1, offset: index })).items[0];
      if (!item || item.matchKind !== 'text') throw new Error('Source text occurrence not found');
      assertRevision();
      let receipt: unknown;
      if (change.op === 'replace') {
        receipt = assistant.run(() => doc.replace({ target: item.target, text: text(change.text, 'replacement') }, { expectedRevision: match.evaluatedRevision }));
      } else if (change.op === 'format') {
        const { bold, italic, underline, align } = change;
        const inline: { bold?: boolean; italic?: boolean; underline?: boolean } = {};
        for (const [key, value] of [['bold', bold], ['italic', italic], ['underline', underline]] as const) {
          if (value === undefined) continue;
          if (typeof value !== 'boolean') throw new Error(`Invalid ${key} flag`);
          inline[key] = value;
        }
        if (align !== undefined) {
          if (Object.keys(inline).length) throw new Error('Apply alignment and inline formatting in separate edits');
          if (align !== 'left' && align !== 'center' && align !== 'right' && align !== 'justify') throw new Error('Invalid paragraph alignment');
          if (item.blocks.length !== 1) throw new Error('Alignment requires text in one paragraph');
          const { nodeType } = item.address;
          if (nodeType !== 'paragraph' && nodeType !== 'heading' && nodeType !== 'listItem') throw new Error('Not a paragraph');
          receipt = assistant.run(() => doc.format.paragraph.setAlignment({ target: { ...item.address, nodeType }, alignment: align }, { expectedRevision: match.evaluatedRevision }));
        } else {
          if (!Object.keys(inline).length) throw new Error('Specify bold, italic, underline or align');
          receipt = assistant.run(() => doc.format.apply({ target: item.target, inline }, { expectedRevision: match.evaluatedRevision }));
        }
      } else {
        throw new Error('Unsupported DOCX edit');
      }
      return checked(receipt);
    },
    /** Routes script calls through the current editor's document operations. */
    script(code, invoke) {
      const doc = api();
      const { operations } = doc.capabilities();
      return runDocumentScript(code, ({ operationId, input, options }) => invoke(() => {
        const name = operationId as keyof typeof operations;
        if (!Object.hasOwn(operations, name) || !operations[name].available) {
          throw new Error(`Unavailable Word operation: ${operationId}. Use doc.capabilities.get() to discover operations.`);
        }
        return assistant.run(() => doc.invoke({ operationId: name, input, options }));
      }));
    },
  };
}
