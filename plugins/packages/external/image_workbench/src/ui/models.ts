import type { ComposeDslContext, ComposeNode } from '../../../../../types/v200/compose-dsl';
import { usesBeeimg } from '../catalog';
import { format, providerName, providerSummary, text } from '../lang';
import type { ProviderId } from '../model';
import { editProfile, fetchModels, readProfiles, saveProfile, type Draft, type Profile } from '../profiles';
import logos from './providerLogos.json';

/** Keeps provider drafts independent from the model being used in the composer. */
export function useModels(ctx: ComposeDslContext, wide: boolean, busy: string,
  run: (action: string, work: () => Promise<void>) => Promise<void>,
  activate: (id: ProviderId, model: string) => void, onError: (message: string) => void) {
  const { UI, Modifier: M } = ctx, colors = ctx.MaterialTheme.colorScheme;
  const [profiles, setProfiles] = ctx.useState<Profile[]>('profiles', []);
  const [preferred, setPreferred] = ctx.useState('preferred', '');
  const [settings, setSettings] = ctx.useState('settings', false);
  const [editing, setEditing] = ctx.useState<ProviderId>('editing-provider', 'openai');
  const [detail, setDetail] = ctx.useState('provider-detail', false);
  const [drafts, setDrafts] = ctx.useState<Partial<Record<ProviderId, Draft>>>('provider-drafts', {});
  const [query, setQuery] = ctx.useState('model-query', '');
  const [remote, setRemote] = ctx.useState<string[]>('fetched-models', []);
  const [adding, setAdding] = ctx.useState('adding-model', false);
  const [limit, setLimit] = ctx.useState('model-limit', 8);
  const current = profiles.find(item => item.provider.id === editing);
  const draft = drafts[editing];
  const shape = { cornerRadius: 12 };
  const decoration = { cornerRadius: 10, isDense: true, borderColor: colors.outlineVariant, focusedBorderColor: colors.primary };

  ctx.useEffect('load-profiles', () => {
    let active = true;
    /** Starts with the user's saved binding and never fetches remote models on mount. */
    async function load(): Promise<void> {
      const result = await readProfiles();
      const initial = result.profiles.find(item => item.provider.id === (result.selection?.provider ?? (result.preferred || 'openai')));
      if (!initial) throw new Error(`${text('providers')} · ${result.preferred}`);
      const initialDraft = !initial.configured ? await editProfile(initial) : null;
      if (!active) return;
      setPreferred(result.preferred); setProfiles(result.profiles); setEditing(initial.provider.id);
      activate(initial.provider.id, result.selection?.model ?? initial.model);
      if (initialDraft) { setDrafts({ [initial.provider.id]: initialDraft }); setSettings(true); }
    }
    void load().catch(error => { if (active) onError(String(error)); });
    return () => { active = false; };
  }, []);

  /** Selects a draft without changing the active service or discarding other edits. */
  function open(id: ProviderId, showDetail: boolean, activeModel?: string): Promise<void> {
    return run('open-provider', async () => {
      const profile = profiles.find(item => item.provider.id === id)!;
      if (!drafts[id]) {
        const form = await editProfile(profile);
        if (activeModel) form.model = activeModel;
        setDrafts({ ...drafts, [id]: form });
      }
      setEditing(id); setSettings(true); setDetail(showDetail); setQuery(''); setAdding(false); setRemote([]); setLimit(8);
    });
  }

  /** Releases unsaved keys and the remote catalog when the editor closes. */
  function close(): void {
    setSettings(false); setDrafts({}); setRemote([]); setQuery(''); setAdding(false); onError('');
  }

  /** Uses the same provider marks as the application model settings. */
  function logo(id: ProviderId): ComposeNode {
    return UI.Box({ width: 34, height: 34, contentAlignment: 'center', modifier: M.background(colors.surfaceContainerLow, { cornerRadius: 10 }) },
      id === 'nanobanana' ? UI.Icon({ name: 'Palette', size: 20, tint: colors.primary })
        : UI.Svg({ source: logos[id], tint: colors.onSurface, width: 21, height: 21 }));
  }

  /** Shows the provider list with its actual saved model and chat binding. */
  function list(): ComposeNode {
    return UI.Column({ fillMaxWidth: true, horizontalAlignment: 'start', padding: 10, spacing: 4 }, [
      UI.Text({ text: text('providers'), style: 'titleMedium', fontWeight: '600', padding: 10 }),
      ...profiles.map(({ provider: { id }, model, configured }) => UI.Row({ key: `provider-${id}`, fillMaxWidth: true,
        spacing: 10, padding: 10, verticalAlignment: 'center', modifier: M.background(wide && editing === id ? colors.secondaryContainer : colors.surfaceContainerLowest, shape),
        ...(!busy ? { onClick: () => open(id, true) } : {}) }, [
        logo(id), UI.Column({ weight: 1, spacing: 3, horizontalAlignment: 'start' }, [
          UI.Text({ text: providerName(id), style: 'titleSmall', fontWeight: '600' }),
          UI.Text({ text: configured ? model : text('unconfigured'), maxLines: 1, style: 'bodySmall', color: colors.onSurfaceVariant }),
        ]),
        ...(preferred === id ? [UI.Text({ text: text('preferred'), style: 'labelSmall', color: colors.primary })] : []),
        UI.Icon({ name: 'ChevronRight', size: 18, tint: colors.onSurfaceVariant }),
      ])),
    ]);
  }

  /** Renders connection fields and a searchable model catalog for the selected provider. */
  function editor(profile: Profile, form: Draft): ComposeNode {
    const { provider } = profile, id = provider.id;
    const search = query.trim();
    const candidates = [...new Set([provider.model, ...provider.models, ...remote])]
      .filter(name => !form.models.includes(name) && name.toLowerCase().includes(search.toLowerCase()));
    const valid = !!form.key.trim() && !!form.address.trim() && !!form.model;
    /** Applies changes to the current draft and invalidates catalogs on connection changes. */
    function change(patch: Partial<Draft>): void {
      if ('key' in patch || 'address' in patch) setRemote([]);
      setDrafts({ ...drafts, [id]: { ...form, ...patch } });
    }
    /** Selects a saved, fetched, preset or manually entered model ID. */
    function select(name: string): void {
      if (!name || /\s/.test(name)) { onError(text('invalidModel')); return; }
      change({ model: name, models: [...new Set([...form.models, name])] });
      setQuery(''); setAdding(false); onError('');
    }
    /** Commits only the selected provider and activates the chosen model in the workbench. */
    function save(makeDefault: boolean): Promise<void> {
      return run('save', async () => {
        const updated = await saveProfile(profile, form, makeDefault, preferred);
        setProfiles(profiles.map(item => item.provider.id === id ? updated : item));
        if (makeDefault) setPreferred(id);
        activate(id, form.model); close();
      });
    }
    /** Displays one model with a direct selection action. */
    function modelRow(name: string): ComposeNode {
      const selected = form.model === name;
      return UI.Row({ key: `model-${name}`, fillMaxWidth: true, verticalAlignment: 'center', spacing: 8,
        paddingHorizontal: 12, paddingVertical: 8, modifier: M.background(selected ? colors.secondaryContainer : colors.surfaceContainerLow, shape),
        ...(!busy ? { onClick: () => select(name) } : {}) }, [
        UI.Icon({ name: selected ? 'CheckCircle' : 'AddCircleOutline', size: 18, tint: colors.primary }),
        UI.Text({ text: name, weight: 1, style: 'bodyMedium', maxLines: 2 }),
        ...(selected ? [UI.Text({ text: text('selectedModel'), style: 'labelMedium', color: colors.primary })]
          : form.models.includes(name) && !(preferred === id && profile.model === name) ? [UI.TextButton({ compact: true,
            text: text('removeModel'), enabled: !busy, onClick: () => change({ models: form.models.filter(value => value !== name) }) })] : []),
      ]);
    }
    const content = [
      UI.Row({ fillMaxWidth: true, verticalAlignment: 'center', spacing: 10 }, [logo(id),
        UI.Column({ weight: 1, spacing: 3, horizontalAlignment: 'start' }, [
          UI.Text({ text: providerName(id), style: 'titleMedium', fontWeight: '600' }),
          UI.Text({ text: providerSummary(id), style: 'bodySmall', color: colors.onSurfaceVariant }),
        ]),
      ]),
      UI.TextField({ key: `${id}-endpoint`, label: text('endpoint'), value: form.address, decoration, singleLine: true,
        fillMaxWidth: true, readOnly: !!busy, onValueChange: address => change({ address }) }),
      UI.TextField({ key: `${id}-key`, label: `${providerName(id)} API Key`, value: form.key, decoration, singleLine: true,
        fillMaxWidth: true, isPassword: true, readOnly: !!busy, onValueChange: key => change({ key }) }),
      ...(usesBeeimg(id) ? [UI.TextField({ label: text('beeimgKeyLabel'), value: form.bee, decoration, singleLine: true,
        fillMaxWidth: true, isPassword: true, readOnly: !!busy, onValueChange: bee => change({ bee }) }),
        UI.Text({ text: text('beeimgHint'), style: 'bodySmall', color: colors.onSurfaceVariant })] : []),
      UI.Row({ fillMaxWidth: true, verticalAlignment: 'center' }, [
        UI.Text({ text: text('models'), style: 'titleSmall', weight: 1, fontWeight: '600' }),
        UI.TextButton({ text: text(adding ? 'collapse' : 'addModel'), enabled: !busy, onClick: () => { setAdding(!adding); setQuery(''); } }),
      ]),
      ...form.models.map(modelRow),
    ];
    if (adding) {
      content.push(UI.TextField({ key: 'model-query', label: text('lookup'), value: query, singleLine: true, fillMaxWidth: true, decoration,
        readOnly: !!busy, onValueChange: value => { setQuery(value); setLimit(8); } }));
      const actions: ComposeNode[] = [];
      if (provider.modelList) actions.push(UI.TextButton({ text: text('fetchModels'), enabled: !busy && !!form.key.trim(),
        onClick: () => run('fetch', async () => { setRemote(await fetchModels(provider, form)); setLimit(8); }) }));
      if (search && !form.models.includes(search) && !candidates.includes(search)) actions.push(UI.TextButton({ text: text('manual'), enabled: !busy, onClick: () => select(search) }));
      if (actions.length) content.push(UI.FlowRow({ spacing: 6 }, actions));
      if (busy === 'fetch') content.push(UI.LinearProgressIndicator({ fillMaxWidth: true }));
      if (remote.length) content.push(UI.Text({ text: format('fetched', remote.length), style: 'labelMedium', color: colors.primary }));
      if (remote.length && id !== 'openrouter' && id !== 'siliconflow') content.push(UI.Text({ text: text('filterHint'), style: 'bodySmall', color: colors.onSurfaceVariant }));
      content.push(...candidates.slice(0, limit).map(modelRow));
      if (candidates.length > limit) content.push(UI.TextButton({ text: text('more'), onClick: () => setLimit(limit + 8) }));
    }
    content.push(UI.FlowRow({ fillMaxWidth: true, horizontalArrangement: 'end', spacing: 8, runSpacing: 6 }, [
      UI.TextButton({ text: text('saveUse'), enabled: !busy && valid, onClick: () => save(false) }),
      UI.Button({ text: text('saveDefault'), enabled: !busy && valid, shape, onClick: () => save(true) }),
    ]));
    return UI.Column({ key: id, padding: wide ? 20 : 14, fillMaxWidth: true, spacing: 12, horizontalAlignment: 'start' }, content);
  }

  /** Shows a master-detail view on desktop and a single navigation level on mobile. */
  function page(canClose: boolean): ComposeNode {
    const items: ComposeNode[] = [];
    if (wide || !detail) items.push(UI.Surface({ weight: 2, shape, containerColor: colors.surfaceContainerLowest }, list()));
    if ((wide || detail) && current && draft) items.push(UI.Surface({ weight: 3, shape, containerColor: colors.surfaceContainerLowest }, editor(current, draft)));
    return UI.Column({ fillMaxWidth: true, spacing: 12 }, [
      UI.Row({ fillMaxWidth: true, verticalAlignment: 'center' }, [
        ...(!wide && detail ? [UI.TextButton({ text: text('back'), enabled: !busy, onClick: () => setDetail(false) })] : []),
        UI.Text({ text: text('modelSettings'), style: 'titleMedium', weight: 1, fontWeight: '600' }),
        ...(canClose ? [UI.TextButton({ text: text('close'), enabled: !busy, onClick: close })] : []),
      ]),
      UI.Row({ fillMaxWidth: true, spacing: 16, verticalAlignment: 'start' }, items),
    ]);
  }

  /** Switches among saved models without modifying the chat default. */
  function picker(provider: ProviderId, model: string, video: boolean): ComposeNode {
    const choices = profiles.filter(item => item.configured).flatMap(item => item.models.map(name => ({ id: item.provider.id, name })));
    return UI.Row({ fillMaxWidth: true, verticalAlignment: 'center', spacing: 8 }, [
      logo(provider),
      UI.DropdownMenu({ weight: 1, label: providerName(provider), text: model, enabled: !busy && !video,
        onClick: index => { const choice = choices[index]; activate(choice.id, choice.name); } },
        choices.map(choice => UI.Text({ text: `${providerName(choice.id)} · ${choice.name}`, maxLines: 2, paddingVertical: 6 }))),
      UI.IconButton({ tooltip: text('modelSettings'), enabled: !busy, onClick: () => open(provider, false, video ? undefined : model) }, UI.Icon({ name: 'Settings', size: 21 })),
    ]);
  }
  return { profiles, settings, page, picker };
}
