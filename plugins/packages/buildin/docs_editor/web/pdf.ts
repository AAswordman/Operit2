import { trackPointers } from './pointers';
import EmbedPDF, { PdfAnnotationIcon, PdfAnnotationSubtype, ZoomMode, type ScrollPlugin, type ZoomPlugin, type AnnotationPlugin, type DocumentManagerPlugin, type ExportPlugin, type FormPlugin, type SelectionPlugin } from '@embedpdf/snippet';
import { natural, text } from '../src/protocol';
import { pageText, type Editor, type EditorOptions } from './editor';

/** Mounts the PDF editor with the Office actions in its main toolbar. */
export async function mountPdf(options: EditorOptions): Promise<Editor> {
  const viewer = EmbedPDF.init({ type: 'container', target: options.root, wasmUrl: new URL('pdfium.wasm', location.href).href, worker: false,
    stamp: { manifests: [] }, fontFallback: null, fonts: { ui: null, signature: null }, tabBar: 'never',
    disabledCategories: ['document-open', 'document-close'],
  });
  if (!viewer) throw new Error('Could not start PDF viewer');
  const registry = await viewer.registry;
  const manager = registry.getPlugin<DocumentManagerPlugin>('document-manager')?.provides();
  const selectionApi = registry.getPlugin<SelectionPlugin>('selection')?.provides();
  const annotations = registry.getPlugin<AnnotationPlugin>('annotation')?.provides();
  const exporter = registry.getPlugin<ExportPlugin>('export')?.provides();
  const form = registry.getPlugin<FormPlugin>('form')?.provides();
  const engine = registry.getEngine();
  if (!manager || !selectionApi || !annotations || !exporter || !engine) throw new Error('PDF editing modules are unavailable');
  const loaded = await manager.openDocumentBuffer({ name: options.info.name, buffer: options.bytes.buffer, documentId: options.info.id }).toPromise();
  const document = await loaded.task.toPromise();
  const surface = viewer.shadowRoot!;
  const pageSelector = '.bg-bg-app div[style*="transform: matrix"] > div[style*="cursor:"]';
  const toolbar = await new Promise<HTMLElement>(resolve => {
    /** Waits for the first laid-out page so the toolbar has its actual fit zoom. */
    function mounted() {
      const toolbar = surface.querySelector<HTMLElement>('[data-epdf-i="main-toolbar"]');
      if (!toolbar || !surface.querySelector(pageSelector)) return;
      observer.disconnect();
      resolve(toolbar);
    }
    const observer = new MutationObserver(mounted);
    observer.observe(surface, { childList: true, subtree: true });
    mounted();
  });
  const slot = window.document.createElement('slot');
  slot.name = options.actions.slot = 'office-actions';
  const style = window.document.createElement('style');
  style.textContent = `
    [data-epdf-i="main-toolbar"] { overflow-x: auto; scrollbar-width: none; }
    slot[name="office-actions"] {
      display: flex; flex: none; position: sticky; right: 0; margin-inline-start: auto;
      background: var(--ep-background-surface); color: var(--ep-foreground-primary);
    }`;
  surface.append(style);
  toolbar.append(slot);
  viewer.append(options.actions);
  const textSelection = selectionApi.forDocument(document.id);
  const annotation = annotations.forDocument(document.id);
  const save = exporter.forDocument(document.id);
  const zoom = registry.getPlugin<ZoomPlugin>('zoom')?.provides().forDocument(document.id);
  const room = options.collaboration;
  const fields = form?.forDocument(document.id);
  const notes = room?.ydoc.getMap<string>('annotations');
  const values = room?.ydoc.getMap<string>('fields');
  const scroll = registry.getPlugin<ScrollPlugin>('scroll')!.provides().forDocument(document.id);
  surface.addEventListener('scroll', options.assistant.refresh, true);
  /** Matches rendered PDF pages to the viewer's current virtual window. */
  function visiblePages(): [string, HTMLElement][] {
    const indexes = scroll.getMetrics().renderedPageIndexes;
    const pages = surface.querySelectorAll<HTMLElement>(pageSelector);
    return pages.length === indexes.length ? [...pages].map((page, i) => [String(indexes[i]), page]) : [];
  }

  /** Projects an AI note onto the same page as the annotation, independently of peer zoom. */
  function markNote(index: number, x: number, y: number) {
    if (!options.assistant.author) return;
    options.assistant.show(options.assistant.author, () => {
      const page = visiblePages().find(([key]) => key === String(index))?.[1];
      if (!page) return [];
      const rect = page.getBoundingClientRect();
      const scale = rect.width / document.pages[index].size.width;
      return [{ left: rect.left + x * scale, top: rect.top + y * scale, width: 20 * scale, height: 20 * scale }];
    });
  }
  let applying = false;
  let fieldChanges = Promise.resolve();
  annotation.onAnnotationEvent(event => {
    if (event.type === 'loaded' || event.committed || applying) return;
    options.changed();
    if (event.annotation.type !== PdfAnnotationSubtype.WIDGET) {
      notes?.set(event.annotation.id, JSON.stringify({ deleted: event.type === 'delete', annotation: event.annotation }));
    }
  });
  fields?.onFieldValueChange(() => {
    if (!fields) return;
    options.changed();
    if (values) for (const [key, value] of Object.entries(fields.getFormValues())) {
      if (values.get(key) !== value) values.set(key, value);
    }
  });
  if (room && notes && values) {
    trackPointers(room, surface, visiblePages);
    /** Reconciles only the affected annotations, preserving local selections and viewport. */
    function applyNotes(ids: Iterable<string>) {
      applying = true;
      try {
        for (const id of ids) {
          const { deleted, annotation: object } = JSON.parse(notes!.get(id)!);
          const current = annotation.getAnnotationById(id);
          if (deleted) {
            if (current) annotation.deleteAnnotation(current.object.pageIndex, id);
          } else if (current) annotation.updateAnnotation(current.object.pageIndex, id, object);
          else {
            annotation.createAnnotation(object.pageIndex, object);
            markNote(object.pageIndex, object.rect.origin.x, object.rect.origin.y);
          }
        }
      } finally { applying = false; }
    }
    /** Serializes PDFium writes to the fields changed by this transaction. */
    function applyFields(keys: Iterable<string>) {
      if (!fields) return;
      const changes = Object.fromEntries([...keys].map(key => [key, values!.get(key)!]));
      if (!Object.keys(changes).length) return;
      fieldChanges = fieldChanges.then(async () => {
        await fields.setFormValues(changes).toPromise();
      }).catch(room!.fail);
    }
    notes.observe((event, tx) => {
      if (tx.origin !== 'remote') return;
      applyNotes(event.keysChanged);
      options.changed();
    });
    values.observe((event, tx) => {
      if (tx.origin !== 'remote') return;
      applyFields(event.keysChanged);
      options.changed();
    });
    applyNotes(notes.keys());
    applyFields(values.keys());
    await fieldChanges;
  }
  async function selection() {
    if (!textSelection.getState().selection) return '';
    return (await textSelection.getSelectedText().toPromise()).join('\n');
  }
  return {
    zoom: zoom && {
      surface: () => surface.querySelector<HTMLElement>('.bg-bg-app > div'),
      get: () => zoom.getState().currentZoomLevel * 100,
      set: percent => zoom.requestZoom(percent / 100),
      fit: () => zoom.requestZoom(ZoomMode.FitWidth),
    },
    selection,
    async snapshot() {
      await fieldChanges;
      await annotation.commit().toPromise();
      return new Uint8Array(await save.saveAsCopy().toPromise());
    },
    async read(section, offset) {
      if (section === 'body') return { pages: document.pages.length };
      if (section === 'selection') return pageText(await selection(), offset);
      if (section.startsWith('page:')) {
        const index = natural(Number(section.slice(5)), 'page') - 1;
        if (!document.pages[index]) throw new Error('Page not found');
        return pageText(await engine.extractText(document, [index]).toPromise(), offset);
      }
      throw new Error('Unknown PDF section');
    },
    async edit(change, assertRevision) {
      if (change.op !== 'note') throw new Error('PDF tool edits add annotations; they do not alter original page text');
      const pageIndex = natural(change.page, 'page') - 1;
      const page = document.pages[pageIndex];
      if (!page) throw new Error('Page not found');
      const contents = text(change.text, 'note', 3000).trim();
      if (!contents) throw new Error('Note cannot be empty');
      const x = natural(change.x ?? 30, 'x');
      const y = natural(change.y ?? 30, 'y');
      if (x + 20 > page.size.width || y + 20 > page.size.height) throw new Error('Note outside page');
      assertRevision();
      const id = crypto.randomUUID();
      options.assistant.run(() => {
        annotation.createAnnotation(pageIndex, { id, pageIndex, type: PdfAnnotationSubtype.TEXT, contents, flags: ['print'], icon: PdfAnnotationIcon.Note,
          rect: { origin: { x, y }, size: { width: 20, height: 20 } }, author: 'Operit AI', strokeColor: '#EAA92D' });
        markNote(pageIndex, x, y);
      });
      await annotation.commit().toPromise();
      return { id, page: pageIndex + 1 };
    },
  };
}
