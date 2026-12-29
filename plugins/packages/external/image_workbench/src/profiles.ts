import { modelKey, PACKAGE_NAME, PROVIDERS, usesBeeimg } from './catalog';
import { text } from './lang';
import type { Provider, ProviderId } from './model';
import { resourceUrl } from './providers/shared';
import { readSetting } from './settings';

export interface Profile {
  provider: Provider;
  configured: boolean;
  model: string;
  models: string[];
}
export interface Draft {
  address: string;
  key: string;
  bee: string;
  model: string;
  models: string[];
}

/** Reads the same saved provider preferences as chat without retaining secrets in the list. */
export async function readProfiles() {
  const [preferred, stored, binding] = await Promise.all([readSetting('IMAGE_PROVIDER'), readSetting('IMAGE_MODEL_LIBRARY'), readSetting('IMAGE_WORKBENCH_SELECTION')]);
  const selection: { provider: ProviderId; model: string } | null = binding ? JSON.parse(binding) : null;
  const library: Partial<Record<ProviderId, string[]>> = stored ? JSON.parse(stored) : {};
  const profiles = await Promise.all(PROVIDERS.map(async provider => {
    const [key, saved] = await Promise.all([readSetting(provider.apiKey), readSetting(modelKey(provider))]);
    const model = saved.trim() || provider.model;
    return { provider, configured: !!key.trim(), model, models: [...new Set([model, ...library[provider.id] ?? []])] };
  }));
  return { preferred, profiles, selection };
}

/** Loads credentials only for the provider whose editor was opened. */
export async function editProfile({ provider, model, models }: Profile): Promise<Draft> {
  const [key, address, bee] = await Promise.all([readSetting(provider.apiKey), readSetting(provider.endpointKey),
    usesBeeimg(provider.id) ? readSetting('BEEIMG_API_KEY') : '']);
  return { key, address: address.trim() || provider.endpoint, bee, model, models };
}

/** Saves provider settings while keeping the global chat binding an explicit choice. */
export async function saveProfile(profile: Profile, draft: Draft, makeDefault: boolean, preferred: string): Promise<Profile> {
  const { provider } = profile;
  const address = draft.address.trim(), selected = draft.model.trim();
  resourceUrl(provider.id, address, '');
  if (!selected || /\s/.test(selected)) throw new Error(text('invalidModel'));
  if (!draft.key.trim()) throw new Error(text('firstUseApiKey'));
  const model = !makeDefault && preferred === provider.id ? profile.model : selected;
  const models = [...new Set([model, selected, ...draft.models])];
  const stored = await readSetting('IMAGE_MODEL_LIBRARY');
  const library = stored ? JSON.parse(stored) : {};
  const values = {
    [provider.apiKey]: draft.key.trim(), [provider.endpointKey]: address, [modelKey(provider)]: model,
    ...(usesBeeimg(provider.id) ? { BEEIMG_API_KEY: draft.bee.trim() } : {}),
    IMAGE_WORKBENCH_SELECTION: JSON.stringify({ provider: provider.id, model: selected }),
    IMAGE_MODEL_LIBRARY: JSON.stringify({ ...library, [provider.id]: models }),
    ...(makeDefault ? { IMAGE_PROVIDER: provider.id } : {}),
  };
  for (const [key, value] of Object.entries(values)) await Tools.SoftwareSettings.writeEnvironmentVariable(PACKAGE_NAME, key, value);
  return { provider, configured: true, model, models };
}

/** Lists models using the edited connection without saving it or generating a paid image. */
export async function fetchModels(provider: Provider, draft: Draft): Promise<string[]> {
  if (!provider.modelList) throw new Error(text('noModels'));
  const url = resourceUrl(provider.id, draft.address, provider.modelList);
  const key = draft.key.trim();
  if (!key) throw new Error(text('firstUseApiKey'));
  const google = provider.id === 'gemini';
  const client = OkHttp.newBuilder().connectTimeout(15000).readTimeout(20000).build();
  const result = await client.newRequest().url(google ? `${url}?pageSize=1000` : url).method('GET')
    .headers(google ? { 'x-goog-api-key': key } : { Authorization: `Bearer ${key}` }).build().execute();
  if (!result.isSuccessful()) throw new Error(`${text('requestError')} (HTTP ${result.statusCode})`);
  const body = JSON.parse(result.content);
  const items = google ? body.models : body.data;
  if (!Array.isArray(items)) throw new Error(text('requestError'));
  const ids = new Set<string>();
  for (const item of items) {
    const id = google ? item.name : item.id;
    if (typeof id === 'string' && id.trim()) ids.add(google ? id.replace(/^models\//, '') : id);
  }
  if (!ids.size) throw new Error(text('noModels'));
  return [...ids].sort();
}
