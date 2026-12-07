import type { ComposeDslContext, ComposeNode } from '../../../../../types/v200/compose-dsl';
import { imageRequestFromFields, PACKAGE_NAME, PROVIDERS, providerById } from '../catalog';
import type { GenerationResult, Provider, ToolResponse, VideoRequest } from '../model';
import { format, providerName, providerSummary, text, type Label } from '../lang.js';

/** Renders a shared generation flow with provider-specific capabilities and uniform results. */
export default function Workbench(ctx: ComposeDslContext): ComposeNode {
  const { UI, Modifier: M } = ctx, colors = ctx.MaterialTheme.colorScheme;
  const [providerId, setProviderId] = ctx.useState('provider', 'openai');
  const provider = providerById(providerId);
  const [mode, setMode] = ctx.useState<'image' | 'video'>('mode', 'image');
  const [prompt, setPrompt] = ctx.useState('prompt', '');
  const [forms, setForms] = ctx.useState<Record<string, Record<string, string>>>('forms', { ...Object.fromEntries(PROVIDERS.map(item => [item.id, { model: item.model }])), xai_video: { model: 'grok-imagine-video' } });
  const formKey = mode === 'video' ? 'xai_video' : provider.id, fields = forms[formKey];
  const [advanced, setAdvanced] = ctx.useState('advanced', false);
  const [settingsOpen, setSettingsOpen] = ctx.useState('settingsOpen', false);
  const [envValues, setEnvValues] = ctx.useState<Record<string, string>>('envValues', {});
  const [settingsReady, setSettingsReady] = ctx.useState('settingsReady', false);
  const [busy, setBusy] = ctx.useState('busy', '');
  const lock = ctx.useRef('operationLock', false);
  const [notice, setNotice] = ctx.useState('notice', '');
  const [error, setError] = ctx.useState('error', '');
  const [history, setHistory] = ctx.useState<GenerationResult[]>('history', []);
  const historyRef = ctx.useRef<GenerationResult[]>('historyRef', history);
  const credentialKeys = [provider.apiKey, ...(provider.endpointKey ? [provider.endpointKey] : []), ...(provider.options.includes('reference_images') ? ['BEEIMG_API_KEY'] : [])];

  ctx.useEffect('credentials', () => {
    let active = true;
    setSettingsReady(false);
    setError('');
    /** Loads the selected provider's credentials from the unified package namespace. */
    async function load(): Promise<void> {
      try {
        const entries = await Promise.all(credentialKeys.map(async key => {
          const value = await Tools.SoftwareSettings.readEnvironmentVariable(PACKAGE_NAME, key);
          return [key, value.value ?? ''];
        }));
        if (active) { setEnvValues(Object.fromEntries(entries)); setSettingsReady(true); }
      } catch (cause) { if (active) setError(String(cause)); }
    }
    void load();
    return () => { active = false; };
  }, [provider.id]);

  /** Updates only the current method's form, preserving each provider's independent inputs. */
  function edit(key: string, value: string): void { setForms({ ...forms, [formKey]: { ...fields, [key]: value } }); }

  /** Serializes side effects and displays the actual failure without issuing another request. */
  async function run(label: string, action: () => Promise<void>): Promise<void> {
    if (lock.current) return;
    lock.current = true; setBusy(label); setError(''); setNotice('');
    try { await action(); } catch (cause) { setError(cause instanceof Error ? cause.message : String(cause)); }
    finally { lock.current = false; setBusy(''); }
  }

  /** Persists only the fields shown for the current provider through the existing settings API. */
  async function saveSettings(): Promise<void> {
    await run(text('savingConfig'), async () => {
      for (const key of credentialKeys) await Tools.SoftwareSettings.writeEnvironmentVariable(PACKAGE_NAME, key, envValues[key].trim());
      setNotice(format('configSaved', providerName(provider.id)));
    });
  }

  /** Selects image resources through the cross-platform host picker. */
  async function pickReference(): Promise<void> {
    await run(text('choosingReference'), async () => {
      const picked = await ctx.openFilePicker({ picker: 'image', allowMultiple: mode === 'image' });
      if (picked.cancelled) return;
      edit(mode === 'image' ? 'reference_images' : 'reference_image', picked.files.map(file => file.path).join('\n'));
    });
  }

  /** Invokes the exact same public generation tool used by assistant tool calls. */
  async function generate(): Promise<void> {
    await run(mode === 'image' ? text('generatingImage') : text('generatingVideo'), async () => {
      let request: Record<string, unknown>;
      if (mode === 'image') request = { ...imageRequestFromFields(provider.id, prompt, fields) };
      else {
        const video: VideoRequest = { provider: 'xai', prompt };
        for (const [key, value] of Object.entries(fields)) {
          if (!value.trim()) continue;
          (video as unknown as Record<string, unknown>)[key] = key === 'duration' ? Number(value) : value.trim();
        }
        if (video.duration !== undefined && (!Number.isInteger(video.duration) || video.duration < 1 || video.duration > 15)) throw new Error(text('videoDurationInvalid'));
        request = { ...video };
      }
      const response = await ctx.callTool<ToolResponse<GenerationResult>>(`${PACKAGE_NAME}:generate_${mode}`, request);
      if (!response.success || !response.data) throw new Error(response.message);
      const next = [response.data, ...historyRef.current].slice(0, 20);
      historyRef.current = next; setHistory(next); setNotice(text('generatedSaved'));
    });
  }

  /** Maps every rendered field key to its typed label so a renamed key fails at compile time. */
  const optionLabels: Record<string, Label> = {
    model: 'model', size: 'size', aspect_ratio: 'aspect_ratio', resolution: 'resolution', count: 'count',
    negative_prompt: 'negative_prompt', optimize_prompt: 'optimize_prompt', watermark: 'watermark',
    file_name: 'file_name', duration: 'duration', seed: 'seed', reference_images: 'reference_images',
    reference_image: 'reference_image', reference_video: 'reference_video',
  };

  /** Builds a consistent labeled parameter field with the native Compose input component. */
  function field(key: string): ComposeNode {
    if (key === 'optimize_prompt' || key === 'watermark') return UI.Column({ spacing: 6 }, [
      UI.Text({ text: text(optionLabels[key]), style: 'labelLarge' }),
      UI.FlowRow({ spacing: 6, runSpacing: 6 }, [['', text('default')], ['true', text('on')], ['false', text('off')]].map(([value, label]) => choice(label, fields[key] === value || fields[key] === undefined && value === '', () => edit(key, value)))),
    ]);
    return UI.TextField({ label: text(key as Label), value: fields[key] ?? '', onValueChange: value => edit(key, value), singleLine: key !== 'reference_images' && key !== 'negative_prompt', minLines: key === 'reference_images' ? 2 : 1, maxLines: 5, readOnly: !!busy, fillMaxWidth: true,
      ...(key === 'resolution' ? { supportingText: UI.Text({ text: mode === 'video' ? text('resolutionVideoHint') : text('resolutionNanoHint') }) } : {}) });
  }

  /** Presents selected and unselected choices through their respective native button contracts. */
  function choice(label: string, selected: boolean, onClick: () => void): ComposeNode {
    return selected ? UI.Button({ text: label, enabled: !busy, onClick }) : UI.OutlinedButton({ enabled: !busy, onClick }, UI.Text({ text: label }));
  }

  /** Renders a themed section that fits both narrow and wide plugin pages. */
  function card(title: string, children: ComposeNode[]): ComposeNode {
    return UI.Card({ fillMaxWidth: true }, UI.Column({ padding: 18, spacing: 14, fillMaxWidth: true, horizontalAlignment: 'start' }, [UI.Text({ text: title, style: 'titleMedium', fontWeight: '600' }), ...children]));
  }

  const options = mode === 'video' ? ['aspect_ratio', 'resolution', 'duration', 'reference_image', 'reference_video'] : provider.options;
  const basic = options.filter(key => ['size', 'aspect_ratio', 'resolution', 'count', 'reference_images', 'reference_image', 'reference_video', 'duration'].includes(key));
  const extra = options.filter(key => !basic.includes(key));
  const content: ComposeNode[] = [
    UI.Row({ fillMaxWidth: true, verticalAlignment: 'center' }, [UI.Icon({ name: 'palette', size: 30, tint: colors.primary }), UI.Spacer({ width: 12 }), UI.Column({ weight: 1, horizontalAlignment: 'start', spacing: 4 }, [UI.Text({ text: text('pageTitle'), style: 'headlineSmall', fontWeight: '600' }), UI.Text({ text: text('pageSubtitle'), style: 'bodyMedium', color: colors.onSurfaceVariant })])]),
    card(text('methodCardTitle'), [UI.FlowRow({ spacing: 8, runSpacing: 8, fillMaxWidth: true }, PROVIDERS.map(item => choice(providerName(item.id), item.id === provider.id, () => { setProviderId(item.id); setMode('image'); setNotice(''); }))), UI.Text({ text: providerSummary(provider.id), color: colors.onSurfaceVariant }),
      ...(provider.id === 'xai' ? [UI.FlowRow({ spacing: 8 }, (['image', 'video'] as const).map(value => choice(value === 'image' ? text('generateImageChoice') : text('generateVideoChoice'), mode === value, () => setMode(value))))] : []),
      UI.TextButton({ text: settingsOpen ? text('hideApiSettings') : text('configureApi'), enabled: !busy, onClick: () => setSettingsOpen(!settingsOpen) }),
      ...(!settingsReady ? [UI.Text({ text: text('readingConfig'), style: 'bodySmall' })] : !envValues[provider.apiKey]?.trim() ? [UI.Text({ text: text('firstUseApiKey'), color: colors.primary })] : []),
    ]),
  ];
  if (settingsOpen && settingsReady) content.push(card(text('apiCardTitle'), [
    ...credentialKeys.map(key => UI.TextField({ label: key === provider.apiKey ? `${providerName(provider.id)} API Key` : key === 'BEEIMG_API_KEY' ? text('beeimgKeyLabel') : text('endpointLabel'), value: envValues[key], onValueChange: value => setEnvValues({ ...envValues, [key]: value }), isPassword: key.endsWith('_API_KEY'), singleLine: true, fillMaxWidth: true, readOnly: !!busy, ...(key === provider.endpointKey ? { placeholder: provider.endpoint } : {}) })),
    UI.Button({ text: text('saveConfig'), enabled: !busy, onClick: saveSettings }),
  ]));
  content.push(card(mode === 'image' ? text('imagePromptCardTitle') : text('videoPromptCardTitle'), [
    UI.TextField({ label: text('promptLabel'), placeholder: text('promptPlaceholder'), value: prompt, onValueChange: setPrompt, minLines: 4, maxLines: 10, fillMaxWidth: true, readOnly: !!busy }),
    field('model'), ...basic.map(field),
    ...(provider.options.includes('reference_images') && mode === 'image' || mode === 'video' ? [UI.TextButton({ text: text('chooseReference'), enabled: !busy, onClick: pickReference })] : []),
    ...(mode === 'image' && provider.options.includes('reference_images') ? [UI.Text({ text: text('beeimgHint'), style: 'bodySmall', color: colors.onSurfaceVariant })] : []),
    UI.TextButton({ text: advanced ? text('hideMoreOptions') : text('moreOptions'), enabled: !busy, onClick: () => setAdvanced(!advanced) }),
    ...(advanced ? [...extra.map(field), field('file_name')] : []),
    UI.Button({ text: busy || (mode === 'image' ? text('startGenerateImage') : text('startGenerateVideo')), enabled: !busy && !!prompt.trim() && settingsReady, onClick: generate, fillMaxWidth: true }),
    ...(busy ? [UI.LinearProgressIndicator({ fillMaxWidth: true })] : []),
  ]));
  if (error) content.push(UI.SelectionContainer({}, UI.Text({ text: error, color: colors.error })));
  if (notice) content.push(UI.Text({ text: notice, color: colors.primary }));
  if (history.length === 0) content.push(card(text('resultsCardTitle'), [UI.Icon({ name: 'image', size: 42, tint: colors.onSurfaceVariant }), UI.Text({ text: text('resultsHint'), color: colors.onSurfaceVariant })]));
  for (const item of history) content.push(card(`${providerName(item.provider)} · ${item.model}`, [
    UI.Text({ text: item.prompt, maxLines: 3, color: colors.onSurfaceVariant }),
    ...item.assets.map(asset => UI.Column({ spacing: 8, fillMaxWidth: true }, [item.kind === 'image' ? UI.Image({ uri: asset.uri, height: 320, fillMaxWidth: true, contentScale: 'fit', contentDescription: item.prompt }) : UI.Markdown({ text: asset.markdown }), UI.SelectionContainer({}, UI.Text({ text: asset.uri, style: 'bodySmall', color: colors.onSurfaceVariant }))])),
    UI.FlowRow({ spacing: 8, runSpacing: 8 }, [UI.TextButton({ text: text('reusePrompt'), enabled: !busy, onClick: () => setPrompt(item.prompt) }), UI.TextButton({ text: text('copyReference'), enabled: !busy, onClick: async () => { await run(text('copying'), async () => { await Tools.System.setClipboardText(item.markdown); setNotice(text('referenceCopied')); }); } })]),
  ]));
  return UI.ScrollArea({ fillMaxSize: true }, UI.Box({ fillMaxWidth: true, contentAlignment: 'topCenter', padding: 16 }, UI.Column({ modifier: M.widthIn(0, 1000), fillMaxWidth: true, spacing: 16, horizontalAlignment: 'start' }, content)));
}
