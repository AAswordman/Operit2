import type { ComposeDslContext, ComposeNode } from '../../../../../types/v200/compose-dsl';
import { imageRequestFromFields, modelKey, PACKAGE_NAME, PROVIDERS, providerById } from '../catalog';
import { galleryIds, loadRecord } from '../gallery';
import { format, providerName, providerSummary, text, type Label } from '../lang';
import type { GenerationResult, GenerationTicket, ProviderId, ToolResponse } from '../model';
import { useEditor } from './editor';
import { previews, useProgress } from './preview';
import { useJob } from './job';
import { readSetting } from '../settings';

type Fields = Record<string, string>;

/** Keeps creation, service setup and the space gallery within one native screen. */
export default function Workbench(ctx: ComposeDslContext): ComposeNode {
  const { UI, Modifier: modifiers } = ctx, colors = ctx.MaterialTheme.colorScheme;
  const [providerId, setProviderId] = ctx.useState<ProviderId>('provider', 'openai');
  const provider = providerById(providerId);
  const [video, setVideo] = ctx.useState('video', false);
  const [prompt, setPrompt] = ctx.useState('prompt', '');
  const [forms, setForms] = ctx.useState<Record<string, Fields>>('forms', { xai_video: { model: 'grok-imagine-video' } });
  const formKey = video ? 'xai_video' : providerId, fields = forms[formKey];
  const [advanced, setAdvanced] = ctx.useState('advanced', false);
  const [settings, setSettings] = ctx.useState('settings', false);
  const [custom, setCustom] = ctx.useState('custom', false);
  const [values, setValues] = ctx.useState<Fields>('credentials', {});
  const [loaded, setLoaded] = ctx.useState('loaded', '');
  const [configured, setConfigured] = ctx.useState('configured', false);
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
  const keys = [provider.apiKey, ...(provider.endpointKey ? [provider.endpointKey] : []), ...(references ? ['BEEIMG_API_KEY'] : [])];
  const editor = useEditor(ctx, { onTask: item => { setGallery(false); setNotice(''); setError(''); setTaskId(item.id); } });
  const progress = useProgress(ctx, task.pending && !task.error ? task.job : null);

  ctx.useEffect('load-service', () => {
    let active = true;
    /** Resolves the saved service once and keeps each provider's unsent form separate. */
    async function load(): Promise<void> {
      if (!loaded) {
        const preferred = await readSetting('IMAGE_PROVIDER');
        if (!active) return;
        if (preferred && preferred !== providerId) { setProviderId(providerById(preferred).id); return; }
      }
      const entries = await Promise.all([...keys, modelKey(provider)].map(async key => [key, await readSetting(key)]));
      if (!active) return;
      const env = Object.fromEntries(entries), connected = !!env[provider.apiKey].trim();
      setCustom(connected || !!(provider.endpointKey && env[provider.endpointKey]));
      if (!forms[providerId]) setForms({ ...forms, [providerId]: { model: env[modelKey(provider)] || provider.model } });
      setValues(env); setConfigured(connected); setSettings(!connected); setLoaded(providerId);
    }
    void load().catch(cause => { if (active) setError(String(cause)); });
    return () => { active = false; };
  }, [providerId]);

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

  /** Publishes the default only after saving the selected service and model. */
  async function save(): Promise<void> {
    await run('save', async () => {
      const endpoint = provider.endpointKey && values[provider.endpointKey].trim();
      if (endpoint && !/^https?:\/\/[^\s?#]+$/.test(endpoint)) throw new Error(text('invalidEndpoint'));
      for (const key of keys) await Tools.SoftwareSettings.writeEnvironmentVariable(PACKAGE_NAME, key, values[key].trim());
      await Tools.SoftwareSettings.writeEnvironmentVariable(PACKAGE_NAME, modelKey(provider), fields.model.trim());
      await Tools.SoftwareSettings.writeEnvironmentVariable(PACKAGE_NAME, 'IMAGE_PROVIDER', providerId);
      setConfigured(true); setSettings(false); setNotice(format('configSaved', providerName(providerId)));
    });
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

  /** Selects the provider and loads its settings before enabling submission. */
  function choose(id: ProviderId): void {
    if (id === providerId) return;
    setProviderId(id); setVideo(false); setAdvanced(false); setNotice(''); setError('');
  }

  /** Builds compact native choices with a single selected state. */
  function choice(label: string, selected: boolean, action: () => void, weight?: number): ComposeNode {
    const props = { enabled: !busy, onClick: action, ...(weight ? { weight } : {}) };
    return selected ? UI.Button({ text: label, ...props }) : UI.OutlinedButton(props, UI.Text({ text: label }));
  }

  /** Keeps optional settings and provider-specific toggles out of the prompt area. */
  function field(key: string): ComposeNode {
    if (key === 'optimize_prompt' || key === 'watermark') return UI.FlowRow({ spacing: 6, runSpacing: 6 }, [
      UI.Text({ text: text(key), style: 'labelLarge' }),
      ...[['', text('default')], ['true', text('on')], ['false', text('off')]].map(([value, label]) => choice(label, (fields[key] ?? '') === value, () => edit(key, value))),
    ]);
    return UI.TextField({ label: text(key as Label), value: fields[key] ?? '', onValueChange: value => edit(key, value),
      singleLine: !['reference_images', 'negative_prompt'].includes(key), maxLines: 4, readOnly: !!busy, fillMaxWidth: true });
  }

  /** Groups inputs in a single low-contrast surface. */
  function panel(content: ComposeNode[]): ComposeNode {
    return UI.Surface({ fillMaxWidth: true, color: colors.surfaceContainerLow, shape: { cornerRadius: 22 } },
      UI.Column({ fillMaxWidth: true, horizontalAlignment: 'start', padding: 16, spacing: 12 }, content));
  }

  /** Offers named services, one required secret and prefilled model and address. */
  function setup(): ComposeNode {
    return panel([
      UI.Column({ spacing: 4, fillMaxWidth: true }, [0, 2, 4].map(index => UI.Row({ spacing: 8, fillMaxWidth: true },
        PROVIDERS.slice(index, index + 2).map(item => choice(providerName(item.id), item.id === providerId, () => choose(item.id), 1))))),
      UI.Text({ text: providerSummary(providerId), style: 'bodySmall', color: colors.onSurfaceVariant }),
      ...keys.filter(key => key !== provider.endpointKey || custom).map(key => UI.TextField({ label: key === provider.apiKey ? `${providerName(providerId)} API Key` : key === 'BEEIMG_API_KEY' ? text('beeimgKeyLabel') : text('endpointLabel'),
        value: values[key], onValueChange: value => setValues({ ...values, [key]: value }), isPassword: key.endsWith('_API_KEY'),
        singleLine: true, fillMaxWidth: true, readOnly: !!busy, ...(key === provider.endpointKey ? { placeholder: provider.endpoint } : {}) })),
      UI.TextButton({ text: text(custom ? 'hideMoreOptions' : 'connectionOptions'), enabled: !busy, onClick: () => setCustom(!custom) }),
      ...(custom ? [field('model')] : []),
      ...(references ? [UI.Text({ text: text('beeimgHint'), style: 'bodySmall', color: colors.onSurfaceVariant })] : []),
      UI.Button({ text: text('saveDefault'), enabled: !busy && !!values[provider.apiKey].trim() && !!fields.model.trim(), onClick: save, fillMaxWidth: true }),
    ]);
  }

  /** Converts shortcuts directly into the parameters supported by this provider. */
  function formats(): ComposeNode {
    const ratio = video || provider.options.includes('aspect_ratio');
    const key = ratio ? 'aspect_ratio' : 'size';
    const presets = ratio ? [['1:1', '1:1'], ['16:9', '16:9'], ['9:16', '9:16']] :
      [['1:1', '1024x1024'], ['3:2', '1536x1024'], ['2:3', '1024x1536']];
    return UI.FlowRow({ spacing: 6, runSpacing: 6 }, [[text('default'), ''], ...presets].map(([label, value]) =>
      choice(label, (fields[key] ?? '') === value && !(ratio && fields.size), () => edit(key, value))));
  }

  /** Places the prompt and main action before any optional controls. */
  function composer(): ComposeNode {
    const options = video ? ['aspect_ratio', 'resolution', 'duration', 'reference_image', 'reference_video'] : provider.options;
    return panel([
      ...(providerId === 'xai' ? [UI.FlowRow({ spacing: 6 }, [choice(text('generateImageChoice'), !video, () => setVideo(false)), choice(text('generateVideoChoice'), video, () => setVideo(true))])] : []),
      UI.TextField({ label: text('promptLabel'), placeholder: text('promptPlaceholder'), value: prompt, onValueChange: setPrompt, minLines: 4, maxLines: 8, fillMaxWidth: true, readOnly: !!busy }),
      formats(),
      UI.FlowRow({ spacing: 8, runSpacing: 4 }, [
        ...(video || references ? [UI.TextButton({ text: text('chooseReference'), enabled: !busy, onClick: () => pick(false) })] : []),
        ...(!video && providerId === 'openai' ? [UI.TextButton({ text: text('chooseSource'), enabled: !busy, onClick: () => pick(true) })] : []),
        UI.TextButton({ text: text(advanced ? 'hideMoreOptions' : 'moreOptions'), enabled: !busy, onClick: () => setAdvanced(!advanced) }),
      ]),
      ...(references ? [UI.Text({ text: text('beeimgHint'), style: 'bodySmall', color: colors.onSurfaceVariant })] : []),
      ...options.filter(key => advanced || key === 'duration' || (key === 'reference_images' || key === 'reference_image') && !!fields[key]).map(field),
      ...(advanced ? [field('model'), field('file_name')] : []),
      UI.Button({ text: text(video ? 'startGenerateVideo' : 'startGenerateImage'), enabled: !busy && !!prompt.trim(), onClick: generate, fillMaxWidth: true }),
    ]);
  }

  /** Reuses the same tap-to-edit image node as the inline chat card. */
  function work(item: GenerationResult): ComposeNode {
    return panel([
      ...previews(ctx, item, editor.open, gallery ? undefined : task.job?.ratio),
      UI.Text({ text: item.prompt, maxLines: 3, style: 'bodyMedium' }),
      UI.Text({ text: `${providerName(item.provider)} · ${item.model}`, style: 'labelMedium', color: colors.onSurfaceVariant }),
      UI.FlowRow({ spacing: 4, runSpacing: 4 }, [
        ...(item.kind === 'image' ? [UI.TextButton({ text: text('editImage'), enabled: !busy, onClick: () => editor.open(item.assets[0].uri) })] : []),
        UI.TextButton({ text: text('reusePrompt'), enabled: !busy, onClick: () => { setPrompt(item.prompt); setGallery(false); } }),
        UI.TextButton({ text: text('copyReference'), enabled: !busy, onClick: () => run('copy', async () => { await Tools.System.setClipboardText(item.markdown); setNotice(text('referenceCopied')); }) }),
      ]),
    ]);
  }

  const content: ComposeNode[] = [UI.Row({ fillMaxWidth: true, verticalAlignment: 'center', spacing: 10 }, [
    UI.Box({ width: 40, height: 40, contentAlignment: 'center', modifier: modifiers.background({ type: 'VerticalGradient', colors: ['#8F72FF', '#4C45BC'] }, { cornerRadius: 14 }) }, UI.Icon({ name: 'AutoAwesome', tint: '#FFFFFF', size: 24 })),
    UI.Text({ text: text(gallery ? 'gallery' : 'pageTitle'), style: 'titleLarge', weight: 1, fontWeight: '700' }),
    UI.TextButton({ text: text(gallery ? 'create' : 'gallery'), enabled: !busy, onClick: () => gallery ? setGallery(false) : browse(true) }),
  ])];
  if (error || task.error) content.push(UI.SelectionContainer({}, UI.Text({ text: error || task.error, color: colors.error })));
  if (notice) content.push(UI.Text({ text: notice, color: colors.primary }));
  if (gallery) {
    content.push(UI.TextButton({ text: text('refresh'), onClick: () => browse(true), enabled: !busy }), ...history.map(work));
    if (!history.length) content.push(UI.Text({ text: text('resultsHint'), color: colors.onSurfaceVariant }));
    if (history.length < ids.length) content.push(UI.TextButton({ text: text('more'), enabled: !busy, onClick: () => browse(false) }));
  } else if (loaded !== providerId) content.push(UI.LinearProgressIndicator({ fillMaxWidth: true }));
  else {
    content.push(UI.Row({ fillMaxWidth: true, verticalAlignment: 'center' }, [
      UI.Text({ text: configured ? `${providerName(providerId)}  ·  ${fields.model}` : text('firstUseApiKey'), weight: 1, maxLines: 2, color: colors.onSurfaceVariant }),
      ...(configured ? [UI.TextButton({ text: text(settings ? 'close' : 'services'), enabled: !busy, onClick: () => { setVideo(false); setSettings(!settings); } })] : []),
    ]));
    if (settings) content.push(setup());
    else {
      content.push(composer());
      if (progress.length) content.push(panel(progress));
      else if (task.result) content.push(work(task.result));
    }
  }
  return UI.ScrollArea({ fillMaxSize: true }, UI.Box({ fillMaxWidth: true, contentAlignment: 'topCenter', padding: 16 },
    UI.Column({ modifier: modifiers.widthIn(0, 760), fillMaxWidth: true, spacing: 12, horizontalAlignment: 'start' }, [...content, ...editor.dialog()])));
}
