import type { ComposeCanvasCommand, ComposeCanvasPathOp, ComposeDslContext, ComposeNode } from '../../../../../types/v200/compose-dsl';
import { PACKAGE_NAME } from '../catalog';
import { format, text } from '../lang';
import { imageMime } from '../providers/shared';
import type { EditRequest, GenerationTicket, ToolResponse } from '../model';
import { imageFrame, inImage, inspectImage, saveMask, type Point, type Region, type Source } from '../selection';

type Destination = { chatId: string } | { onTask: (item: GenerationTicket) => void };

/** Submits one explicit user instruction to the conversation that owns the image. */
async function sendEdit(chatId: string, request: EditRequest, onSending: () => void): Promise<void> {
  const paths = request.mask ? [request.image, request.mask] : [request.image];
  const attachments = await Promise.all(paths.map(async (path, index) => {
    const file = await Tools.Files.exists(path);
    if (!file.exists || file.isDirectory || !file.size) throw new Error(`Invalid image: ${path}`);
    return { filePath: path, vfsPath: path, nodeId: null, fileName: path.slice(path.lastIndexOf('/') + 1),
      mimeType: imageMime(path), fileSize: file.size, content: index === 0 ? text('editInstruction') : text('maskInstruction') };
  }));
  onSending();
  const response = await Tools.Chat.sendMessage({
    kind: 'submit', chatId, runtime: 'main', turn: { kind: 'execute' }, notifyReply: false,
    input: { text: request.prompt, attachments, replyToMessageTimestamp: null },
  });
  if (response.outcome.type === 'blocked') throw new Error(response.outcome.message || text('editBlocked'));
  if (response.outcome.type === 'not_persisted') throw new Error(text('editBlocked'));
}

/** Shares the same fullscreen, image-relative lasso between chat cards and the gallery. */
export function useEditor(ctx: ComposeDslContext, destination: Destination) {
  const { UI, Modifier: modifiers } = ctx;
  const [uri, setUri] = ctx.useState('editor-uri', '');
  const [source, setSource] = ctx.useState<Source | null>('editor-source', null);
  const [size, setSize] = ctx.useState('editor-size', { width: 0, height: 0 });
  const [prompt, setPrompt] = ctx.useState('editor-prompt', '');
  const [regions, setRegions] = ctx.useState<Region[]>('editor-regions', []);
  const [preview, setPreview] = ctx.useState<Region>('editor-preview', []);
  const stroke = ctx.useRef<Region>('editor-stroke', []);
  const [error, setError] = ctx.useState('editor-error', '');
  const [busy, setBusy] = ctx.useState('editor-busy', false);
  const [sending, setSending] = ctx.useState('editor-sending', false);
  const submitting = ctx.useRef('editor-submitting', false);
  const chat = 'chatId' in destination;

  ctx.useEffect('editor-geometry', () => {
    let active = true;
    if (uri) void inspectImage(uri).then(value => { if (active) setSource(value); }, cause => { if (active) setError(String(cause)); });
    return () => { active = false; };
  }, [uri]);

  /** Drops every selection and draft when switching originals. */
  function open(path: string): void {
    if (submitting.current) return;
    stroke.current = [];
    setSource(null); setRegions([]); setPreview([]); setPrompt(''); setError(''); setUri(path);
  }

  /** Closes only after the current user action releases its source. */
  function close(): void { if (!submitting.current) setUri(''); }

  /** Commits a mask only for a nonempty selection; whole-image editing is explicit. */
  async function submit(): Promise<void> {
    if (!source || !prompt.trim() || submitting.current || stroke.current.length) return;
    submitting.current = true; setBusy(true); setError('');
    try {
      const credential = await Tools.SoftwareSettings.readEnvironmentVariable(PACKAGE_NAME, 'OPENAI_API_KEY');
      if (!credential.value?.trim()) throw new Error(text('editKey'));
      const request: EditRequest = { image: source.uri, prompt: prompt.trim() };
      if (regions.length) request.mask = await saveMask(source, regions);
      if ('chatId' in destination) await sendEdit(destination.chatId, request, () => setSending(true));
      else {
        const result = await ctx.callTool<ToolResponse<GenerationTicket>>(`${PACKAGE_NAME}:edit_image`, { ...request });
        if (!result.success || !result.data) throw new Error(result.message);
        destination.onTask(result.data);
      }
      setUri('');
    } catch (cause) { setError(String(cause)); }
    finally { submitting.current = false; setBusy(false); setSending(false); }
  }

  /** Draws normalized contours in the current viewport, excluding the image letterbox. */
  function canvas(image: Source): ComposeNode {
    const frame = imageFrame(image, size), commands: ComposeCanvasCommand[] = [];
    for (const region of [...regions, preview]) {
      if (!region.length) continue;
      const path: ComposeCanvasPathOp[] = region.map((point, index) => ({ type: index ? 'LineTo' : 'MoveTo',
        x: frame.left + point.x * frame.width, y: frame.top + point.y * frame.height }));
      path.push({ type: 'Close' });
      commands.push({ type: 'DrawPath', path, color: '#5533DCCD', style: 'fill' },
        { type: 'DrawPath', path, color: '#BF12223D', style: 'stroke', strokeWidth: 4 },
        { type: 'DrawPath', path, color: '#81FFF5', style: 'stroke', strokeWidth: 2 });
    }
    /** Starts a new contour only inside the source image. */
    function begin(point: Point): void {
      const start = inImage(point, frame, true);
      stroke.current = start && !submitting.current ? [start] : [];
      setPreview(stroke.current);
    }
    /** Samples by visible distance to avoid dispatching duplicate subpixel strokes. */
    function move(point: Point): void {
      const current = stroke.current, last = current[current.length - 1];
      const next = inImage(point, frame, false);
      if (!last || !next || Math.hypot((last.x - next.x) * frame.width, (last.y - next.y) * frame.height) < 2) return;
      stroke.current = [...current, next]; setPreview(stroke.current);
    }
    /** Discards only the in-progress contour. */
    function cancel(): void { stroke.current = []; setPreview([]); }
    /** Auto-closes a lasso and rejects accidental lines. */
    function end(): void {
      const current = stroke.current;
      if (!current.length) return;
      cancel();
      const area = current.reduce((sum, point, index) => {
        const next = current[(index + 1) % current.length];
        return sum + point.x * next.y - point.y * next.x;
      }, 0);
      if (Math.abs(area) * frame.width * frame.height < 16) { setError(text('noSelection')); return; }
      setError(''); setRegions([...regions, current]);
    }
    return UI.Canvas({ key: 'selection', fillMaxSize: true, commands, onSizeChanged: value => setSize({ width: value.width, height: value.height }),
      modifier: modifiers.dragGestures({ onDragStart: begin, onDrag: move, onDragEnd: end, onDragCancel: cancel }) });
  }

  /** Leaves the source image visible while the host reads its dimensions. */
  function dialog(): ComposeNode[] {
    if (!uri) return [];
    if (sending) return [UI.LinearProgressIndicator({ fillMaxWidth: true })];
    return [UI.Dialog({ key: 'image-editor', onDismissRequest: close, closeOnDismissRequest: false,
      properties: { fullscreen: true, usePlatformDefaultWidth: false, dismissOnClickOutside: false } },
    UI.Column({ fillMaxSize: true, spacing: 8, padding: 12, modifier: modifiers.safeDrawingPadding().imePadding() }, [
      UI.Row({ fillMaxWidth: true, verticalAlignment: 'center' }, [
        UI.Text({ text: text('editImage'), style: 'titleMedium', weight: 1 }),
        UI.TextButton({ text: text('original'), enabled: !busy, onClick: async () => {
          try { await Tools.Files.open(uri); } catch (cause) { setError(String(cause)); }
        } }), UI.TextButton({ text: text('close'), enabled: !busy, onClick: close }),
      ]),
      UI.Box({ fillMaxWidth: true, weight: 1, contentAlignment: 'center', modifier: modifiers.clip({ cornerRadius: 18 }).background('surfaceContainerHigh') }, [
        UI.Image({ uri, contentDescription: text('editImage'), fillMaxSize: true, contentScale: 'inside' }),
        ...(source ? [canvas(source)] : []),
      ]),
      UI.Row({ fillMaxWidth: true, verticalAlignment: 'center' }, [
        UI.Text({ text: regions.length ? format('selected', regions.length) : text('editHint'), weight: 1, style: 'bodySmall' }),
        UI.TextButton({ text: text('undo'), enabled: !busy && !!regions.length, onClick: () => setRegions(regions.slice(0, -1)) }),
        UI.TextButton({ text: text('clear'), enabled: !busy && !!regions.length, onClick: () => setRegions([]) }),
      ]),
      UI.TextField({ label: text('editPrompt'), value: prompt, onValueChange: setPrompt, fillMaxWidth: true, maxLines: 3, readOnly: busy }),
      UI.Text({ text: error || text('editService'), style: 'bodySmall', color: error ? 'error' : 'onSurfaceVariant', maxLines: 3 }),
      UI.Button({ text: busy ? text('editBusy') : `${text(chat ? 'sendEdit' : 'directEdit')} · ${regions.length ? format('selected', regions.length) : text('whole')}`,
        enabled: !!source && !busy && !!prompt.trim() && !preview.length, fillMaxWidth: true, onClick: submit }),
    ]))];
  }
  return { open, dialog };
}
