import type { ComposeDslContext, ComposeNode } from '../../../../../types/v200/compose-dsl';
import { imageRequestFromFields, PACKAGE_NAME, providerById, usesBeeimg } from '../catalog';
import { galleryIds, loadRecord } from '../gallery';
import { providerName, text, type Label } from '../lang';
import type { GenerationResult, GenerationTicket, ProviderId, ToolResponse } from '../model';
import { useEditor } from './editor';
import { previews, useProgress } from './preview';
import { useJob } from './job';
import { useModels } from './models';

type Fields = Record<string, string>;

/** Keeps creation, service setup and the space gallery within one native screen. */
export default function Workbench(ctx: ComposeDslContext): ComposeNode {
  const { UI, Modifier: modifiers } = ctx, colors = ctx.MaterialTheme.colorScheme;
  const [width, setWidth] = ctx.useState('viewport-width', 0);
  const wide = width >= 820;
  const [providerId, setProviderId] = ctx.useState<ProviderId>('provider', 'openai');
  const provider = providerById(providerId);
  const [video, setVideo] = ctx.useState('video', false);
  const [prompt, setPrompt] = ctx.useState('prompt', '');
  const [forms, setForms] = ctx.useState<Record<string, Fields>>('forms', { xai_video: { model: 'grok-imagine-video' } });
  const formKey = video ? 'xai_video' : providerId, fields = forms[formKey];
  const [advanced, setAdvanced] = ctx.useState('advanced', false);
  const [operation, setBusy] = ctx.useState('busy', '');
  const lock = ctx.useRef('operation', false);
  const [error, setError] = ctx.useState('error', '');
  const [notice, setNotice] = ctx.useState('notice', '');
  const [gallery, setGallery] = ctx.useState('gallery', false);
  const [ids, setIds] = ctx.useState<string[]>('ids', []);
  const [history, setHistory] = ctx.useState<GenerationResult[]>('history', []);
  const [taskId, setTaskId] = ctx.useState('generation-task', '');
  const task = useJob(ctx, taskId);
  const busy = operation || (task.pending ? 'generate' : '');
  const references = provider.options.includes('reference_images');
  const editor = useEditor(ctx, { onTask: item => { setGallery(false); setNotice(''); setError(''); setTaskId(item.id); } });
  const progress = useProgress(ctx, task.pending && !task.error ? task.job : null, true);

  const models = useModels(ctx, wide, busy, run, activate, setError);

  /** Changes only the workbench model, keeping each provider's image options separate. */
  function activate(id: ProviderId, model: string): void {
    setProviderId(id); setVideo(false); setAdvanced(false); setError(''); setNotice('');
    setForms({ ...forms, [id]: { ...forms[id], model } });
  }

  /** Serializes paid actions and presents errors at the point of interaction. */
  async function run(action: string, work: () => Promise<void>): Promise<void> {
    if (lock.current || task.pending) return;
    lock.current = true; setBusy(action); setError(''); setNotice('');
    try { await work(); } catch (cause) { setError(cause instanceof Error ? cause.message : String(cause)); }
    finally { lock.current = false; setBusy(''); }
  }

  /** Updates only the active method, keeping mutually exclusive dimensions separate. */
  function edit(key: string, value: string): void {
    const next = { ...fields, [key]: value };
    if (providerId === 'minimax' && (key === 'size' || key === 'aspect_ratio')) delete next[key === 'size' ? 'aspect_ratio' : 'size'];
    setForms({ ...forms, [formKey]: next });
  }

  /** Reads a bounded page of independent manifests, including generations made in chat. */
  async function browse(reset: boolean): Promise<void> {
    await run('browse', async () => {
      const records = reset ? await galleryIds() : ids;
      const previous = reset ? [] : history;
      const next = await Promise.all(records.slice(previous.length, previous.length + 6).map(loadRecord));
      setIds(records); setHistory([...previous, ...next]); setGallery(true);
    });
  }

  /** Chooses a local source for the editor or reference-capable generation methods. */
  async function pick(editing: boolean): Promise<void> {
    await run('pick', async () => {
      const picked = await ctx.openFilePicker({ picker: 'image', allowMultiple: !editing && !video });
      if (picked.cancelled || !picked.files.length) return;
      if (editing) editor.open(picked.files[0].path);
      else edit(video ? 'reference_image' : 'reference_images', picked.files.map(file => file.path).join('\n'));
    });
  }

  /** Sends the same typed tool request as chat, with no duplicate HTTP path. */
  async function generate(): Promise<void> {
    await run('generate', async () => {
      const request: Record<string, unknown> = video ? { provider: 'xai', prompt } : { ...imageRequestFromFields(providerId, prompt, fields) };
      if (video) for (const [key, value] of Object.entries(fields)) {
        if (value.trim()) request[key] = key === 'duration' ? Number(value) : value.trim();
      }
      const response = await ctx.callTool<ToolResponse<GenerationTicket>>(`${PACKAGE_NAME}:${video ? 'generate_video' : 'generate_image'}`, request);
      if (!response.success || !response.data) throw new Error(response.message);
      setTaskId(response.data.id);
    });
  }

  /** Uses compact controls with a single highlighted selection. */
  function choice(label: string, selected: boolean, action: () => void, weight?: number): ComposeNode {
    const props = { enabled: !busy, onClick: action, shape: { cornerRadius: 10 }, height: 42,
      contentPadding: { horizontal: 10, vertical: 10 }, ...(weight ? { weight } : {}) };
    return UI.Button({ ...props, text: label,
      containerColor: selected ? colors.primaryContainer : colors.surface,
      contentColor: selected ? colors.onPrimaryContainer : colors.onSurfaceVariant,
      border: { width: 1, color: selected ? colors.primary : colors.outlineVariant } });
  }

  const decoration = { cornerRadius: 12, filled: true, fillColor: colors.surfaceContainerLowest,
    borderColor: colors.outlineVariant, focusedBorderColor: colors.primary };
  const button = { fillMaxWidth: true, height: 46, shape: { cornerRadius: 12 } };

  /** Keeps optional settings and provider-specific toggles out of the prompt area. */
  function field(key: string): ComposeNode {
    if (key === 'optimize_prompt' || key === 'watermark') return UI.FlowRow({ spacing: 6, runSpacing: 6 }, [
      UI.Text({ text: text(key), style: 'labelLarge' }),
      ...[['', text('default')], ['true', text('on')], ['false', text('off')]].map(([value, label]) => choice(label, (fields[key] ?? '') === value, () => edit(key, value))),
    ]);
    if (key === 'quality') {
      const values = ['', 'auto', 'low', 'medium', ...(providerId === 'xai' ? [] : ['high'])];
      return UI.DropdownMenu({ label: text('quality'), text: fields.quality || text('default'), enabled: !busy, fillMaxWidth: true,
        onClick: index => edit('quality', values[index]) }, values.map(value => UI.Text({ text: value || text('default'), paddingVertical: 6 })));
    }
    const label = providerId === 'gemini' && key === 'reference_images' ? text('localReferences') : text(key as Label);
    return UI.TextField({ decoration, label, value: fields[key] ?? '', onValueChange: value => edit(key, value),
      singleLine: !['reference_images', 'negative_prompt'].includes(key), maxLines: 4, readOnly: !!busy, fillMaxWidth: true });
  }

  /** Keeps controls and preview aligned to the same surface inset. */
  function panel(content: ComposeNode[]): ComposeNode {
    const shape = { cornerRadius: 18 };
    return UI.Surface({ fillMaxWidth: true, containerColor: colors.surfaceContainerLowest, shape },
      UI.Column({ fillMaxWidth: true, horizontalAlignment: 'start', padding: wide ? 20 : 14, spacing: 14 }, content));
  }

  /** Places related sections side by side only when each has room for its controls. */
  function sections(left: ComposeNode, right: ComposeNode): ComposeNode {
    if (!wide) return UI.Column({ fillMaxWidth: true, spacing: 14 }, [left, right]);
    return UI.Row({ fillMaxWidth: true, spacing: 20, verticalAlignment: 'start' }, [
      UI.Box({ weight: 4 }, left), UI.Box({ weight: 5 }, right),
    ]);
  }

  /** Converts shortcuts directly into the parameters supported by this provider. */
  function formats(): ComposeNode {
    const ratio = video || provider.options.includes('aspect_ratio');
    const key = ratio ? 'aspect_ratio' : 'size';
    const presets = ratio ? [['1:1', '1:1'], ['16:9', '16:9'], ['9:16', '9:16']] :
      providerId === 'siliconflow' && fields.model === 'Qwen/Qwen-Image' ? [['1:1', '1328x1328'], ['16:9', '1664x928'], ['9:16', '928x1664']] :
      [['1:1', '1024x1024'], ['3:2', '1536x1024'], ['2:3', '1024x1536']];
    return UI.Row({ fillMaxWidth: true, spacing: 6 }, [[text('default'), ''], ...presets].map(([label, value]) =>
      choice(label, (fields[key] ?? '') === value && !(ratio && fields.size), () => edit(key, value), 1)));
  }

  /** Keeps the service, prompt and framing controls together. */
  function composer(): ComposeNode {
    const options = video ? ['aspect_ratio', 'resolution', 'duration', 'reference_image', 'reference_video'] : provider.options;
    return panel([
      models.picker(providerId, fields.model, video),
      ...(providerId === 'xai' ? [UI.Row({ fillMaxWidth: true, spacing: 6 }, [
        choice(text('generateImageChoice'), !video, () => setVideo(false), 1), choice(text('generateVideoChoice'), video, () => setVideo(true), 1),
      ])] : []),
      UI.Text({ text: text('promptLabel'), style: 'labelLarge', color: colors.onSurfaceVariant }),
      UI.TextField({ key: 'prompt', decoration, placeholder: text('promptPlaceholder'), value: prompt,
        onValueChange: setPrompt, minLines: wide ? 5 : 4, maxLines: 9, fillMaxWidth: true, readOnly: !!busy }),
      UI.Text({ text: text('preset'), style: 'labelLarge', color: colors.onSurfaceVariant }),
      formats(),
      UI.FlowRow({ spacing: 8, runSpacing: 4 }, [
        ...(video || references ? [UI.TextButton({ text: text('chooseReference'), enabled: !busy, onClick: () => pick(false) })] : []),
        ...(!video && providerId === 'openai' ? [UI.TextButton({ text: text('chooseSource'), enabled: !busy, onClick: () => pick(true) })] : []),
        UI.TextButton({ text: text(advanced ? 'hideMoreOptions' : 'moreOptions'), enabled: !busy, onClick: () => setAdvanced(!advanced) }),
      ]),
      ...(usesBeeimg(providerId) ? [UI.Text({ text: text('beeimgHint'), style: 'bodySmall', color: colors.onSurfaceVariant })] : []),
      ...options.filter(key => advanced || key === 'duration' || (key === 'reference_images' || key === 'reference_image') && !!fields[key]).map(field),
      ...(advanced ? [...(video ? [field('model')] : []), field('file_name')] : []),
      UI.Button({ ...button, text: text(video ? 'startGenerateVideo' : 'startGenerateImage'), enabled: !busy && !!prompt.trim(), onClick: generate }),
    ]);
  }

  /** Keeps the original image proportions and its actions together. */
  function work(item: GenerationResult): ComposeNode {
    return panel([
      ...(!gallery ? [UI.Text({ text: text('saved'), style: 'labelLarge', color: colors.primary })] : []),
      ...previews(ctx, item, editor.open, gallery ? 'gallery' : 'workbench'),
      UI.Column({ fillMaxWidth: true, horizontalAlignment: 'start', spacing: 4 }, [
        UI.Text({ text: item.prompt, maxLines: 3, style: 'bodyMedium' }),
        UI.Text({ text: `${providerName(item.provider)} · ${item.model}`, style: 'labelMedium', color: colors.onSurfaceVariant }),
      ]),
      UI.FlowRow({ spacing: 4, runSpacing: 4 }, [
        ...(item.kind === 'image' ? [UI.TextButton({ compact: true, text: text('editImage'), enabled: !busy, onClick: () => editor.open(item.assets[0].uri) })] : []),
        UI.TextButton({ compact: true, text: text('reusePrompt'), enabled: !busy, onClick: () => { setPrompt(item.prompt); setGallery(false); } }),
        UI.TextButton({ compact: true, text: text('copyReference'), enabled: !busy, onClick: () => run('copy', async () => { await Tools.System.setClipboardText(item.markdown); setNotice(text('referenceCopied')); }) }),
      ]),
    ]);
  }

  /** Shows an illustrated empty canvas until a generation has started. */
  function emptyCanvas(hint: string): ComposeNode {
    return UI.Box({ fillMaxWidth: true, height: wide ? 420 : 180, contentAlignment: 'center',
      modifier: modifiers.background(colors.surfaceContainerLow, { cornerRadius: 14 }) },
      UI.Column({ spacing: 12, padding: 12, horizontalAlignment: 'center' }, [
        UI.Svg({ width: wide ? 214 : 124, height: wide ? 154 : 88, source: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 240 170">
          <rect x="39" y="20" width="161" height="120" rx="12" fill="#B8B5EC" transform="rotate(10 120 80)"/>
          <g transform="rotate(-7 120 85)">
            <rect x="31" y="24" width="174" height="126" rx="12" fill="#FFFDF7" stroke="#CBC9DD"/>
            <path fill="#DBE7FA" d="M41 34h154v98H41z"/><circle cx="147" cy="67" r="21" fill="#FFBC70"/>
            <path fill="#91BABA" d="M41 93l33-21 43 28 46-18 32 17v33H41Z"/>
            <path fill="#467C86" d="M41 116l50-21 53 21 51-9v25H41Z"/>
            <path fill="#2E526D" d="M41 112q28 0 74 15 40-23 80-32v37H41Z"/>
          </g>
          <path fill="#9984DF" d="M209 15q0 17 16 18-16 0-16 18 0-18-16-18 16-1 16-18Z"/>
        </svg>` }),
        UI.Text({ text: hint, style: 'bodyMedium', textAlign: 'center', color: colors.onSurfaceVariant }),
      ]));
  }

  /** Uses fixed column widths even when the final row is incomplete. */
  function galleryRows(): ComposeNode[] {
    if (!history.length) return [emptyCanvas(text('resultsHint'))];
    const columns = width >= 1040 ? 3 : width >= 680 ? 2 : 1;
    const rows: ComposeNode[] = [];
    for (let index = 0; index < history.length; index += columns) {
      const cells = history.slice(index, index + columns).map(item => UI.Box({ weight: 1, key: item.id }, work(item)));
      while (cells.length < columns) cells.push(UI.Spacer({ weight: 1 }));
      rows.push(UI.Row({ fillMaxWidth: true, spacing: 16, verticalAlignment: 'start' }, cells));
    }
    return rows;
  }

  const content = [UI.Row({ fillMaxWidth: true, verticalAlignment: 'center', spacing: 8 }, [
    UI.Text({ text: text(gallery ? 'gallery' : 'pageTitle'), style: 'titleLarge', weight: 1, fontWeight: '700' }),
    ...(gallery ? [UI.TextButton({ text: text('refresh'), onClick: () => browse(true), enabled: !busy })] : []),
    UI.Button({ text: text(gallery ? 'create' : 'gallery'), shape: { cornerRadius: 12 }, enabled: !busy,
      containerColor: colors.secondaryContainer, contentColor: colors.onSecondaryContainer,
      onClick: () => gallery ? setGallery(false) : browse(true) }),
  ])];
  if (error) content.push(UI.SelectionContainer({}, UI.Text({ text: error, color: colors.error })));
  if (notice) content.push(UI.Text({ text: notice, color: colors.primary }));
  if (gallery) {
    content.push(...galleryRows());
    if (history.length < ids.length) content.push(UI.TextButton({ text: text('more'), enabled: !busy, onClick: () => browse(false) }));
  } else if (!models.profiles.length) {
    if (!error) content.push(UI.LinearProgressIndicator({ fillMaxWidth: true }));
  } else if (models.settings) {
    content.push(models.page(models.profiles.some(item => item.provider.id === providerId && item.configured)));
  } else {
    const preview = task.result ? work(task.result) : panel([
      UI.Text({ text: text('resultsCardTitle'), style: 'titleMedium', fontWeight: '600' }),
      ...(task.error ? [UI.SelectionContainer({}, UI.Text({ text: task.error, color: colors.error }))]
        : task.pending ? progress : [emptyCanvas(text('previewHint'))]),
    ]);
    content.push(sections(composer(), preview));
  }
  return UI.Box({ modifier: modifiers.fillMaxSize().background(colors.surfaceContainerLow).onSizeChanged(size => {
    if (width !== size.width) setWidth(size.width);
  }), contentAlignment: 'topCenter' }, UI.ScrollArea({ fillMaxSize: true },
    UI.Box({ fillMaxWidth: true, contentAlignment: 'topCenter', padding: wide ? 24 : 12 },
      UI.Column({ modifier: modifiers.widthIn(0, gallery ? 1160 : 1080), fillMaxWidth: true, spacing: wide ? 20 : 14,
        horizontalAlignment: 'start' }, [...content, ...editor.dialog()]))));
}
