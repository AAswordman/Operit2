import { PROVIDERS, modelKey, providerById, usesBeeimg, validateEdit, validateImageRequest, validateVideoRequest } from './catalog';
import { newId, publish } from './gallery';
import { providerName } from './lang.js';
import type { EditRequest, GeneratedAsset, GenerationResult, ImageRequest, Provider, VideoRequest } from './model';
import { editImage as openaiEdit, generateImage as openai, generateOpenRouter as openrouter } from './providers/openai_draw';
import { generateImage as gemini } from './providers/gemini_draw';
import { generateImage as siliconflow } from './providers/siliconflow_draw';
import { generateImage as qwen } from './providers/qwen_draw';
import { generateImage as zhipu } from './providers/zhipu_draw';
import { generateImage as xai, generateVideo as xaiVideo } from './providers/xai_draw';
import { generateImage as minimax } from './providers/minimax_draw';
import { generateImage as nanobanana } from './providers/nanobanana_draw';
import type { ProviderResult, ResolvedImageRequest } from './providers/shared';
import { readSetting } from './settings';

const ADAPTERS: Record<ImageRequest['provider'], (input: ResolvedImageRequest) => Promise<ProviderResult>> = { openai, qwen, zhipu, xai, minimax, nanobanana, gemini, openrouter, siliconflow };

/** Reports available generation methods and credential readiness without disclosing secrets. */
export async function listMethods() {
  const preferred = await readSetting('IMAGE_PROVIDER');
  return Promise.all(PROVIDERS.map(async provider => ({ ...provider, model: await selectedModel(provider), preferred: provider.id === preferred, configured: !!(await readSetting(provider.apiKey)).trim(), edit: provider.id === 'openai', video: provider.id === 'xai' })));
}

/** Applies the user's saved image model unless this request explicitly specifies one. */
async function selectedModel(provider: Provider, model?: string): Promise<string> {
  if (model !== undefined) return model.trim();
  const saved = (await readSetting(modelKey(provider))).trim();
  return saved || provider.model;
}

/** Requires only the selected provider's credential before starting network or file operations. */
async function requireCredentials(provider: Provider, references: string[] = []): Promise<void> {
  if (!(await readSetting(provider.apiKey)).trim()) throw new Error(`请在生图工作台中配置 ${providerName(provider.id)} 的 API Key。`);
  if (usesBeeimg(provider.id) && references.some(uri => !/^https?:\/\//.test(uri)) && !(await readSetting('BEEIMG_API_KEY')).trim()) throw new Error('使用本地参考图需要先配置 Beeimg API Key，参考图将上传到 Beeimg。');
}

/** Builds one stable asset contract for workbench previews and assistant responses. */
function result(provider: Provider, kind: 'image' | 'video', raw: ProviderResult, source?: string): Promise<GenerationResult> {
  const paths = raw.files.map(file => file.file_path);
  if (paths.length === 0 || paths.some(path => typeof path !== 'string' || !path)) throw new Error('生成服务未返回有效的文件路径。');
  const assets: GeneratedAsset[] = paths.map(uri => ({ uri, markdown: kind === 'image' ? `![生成的图片](${uri})` : `<video controls src="${uri}"></video>` }));
  return publish({ id: newId(), provider: provider.id, kind, prompt: raw.prompt, model: raw.model, assets, markdown: assets.map(asset => asset.markdown).join('\n\n'), created_at: Date.now(), ...(source === undefined ? {} : { source }) });
}

/** Translates the shared image request into the selected provider's transport exactly once. */
export async function generateImage(input: ImageRequest): Promise<GenerationResult> {
  const request = await prepareImage(input);
  return result(providerById(request.provider), 'image', await ADAPTERS[request.provider](request));
}

/** Validates and snapshots the selected model before accepting a durable task. */
export async function prepareImage(input: ImageRequest): Promise<ResolvedImageRequest> {
  const provider = providerById(input.provider);
  const model = input.model === undefined ? await selectedModel(provider) : input.model;
  validateImageRequest({ ...input, model });
  await requireCredentials(provider, input.reference_images);
  return { ...input, prompt: input.prompt.trim(), model: model.trim() };
}

/** Edits against the OpenAI-compatible endpoint, including images created by other providers. */
export async function editImage(input: EditRequest): Promise<GenerationResult> {
  const request = await prepareEdit(input);
  return result(providerById('openai'), 'image', await openaiEdit(request), input.image);
}

/** Rejects invalid edit requests before returning an accepted task ID. */
export async function prepareEdit(input: EditRequest): Promise<EditRequest & { model: string }> {
  validateEdit(input);
  const provider = providerById('openai');
  await requireCredentials(provider);
  return { ...input, prompt: input.prompt.trim(), model: await selectedModel(provider, input.model) };
}

/** Preserves xAI video generation behind a shared provider, prompt, reference and asset contract. */
export async function generateVideo(input: VideoRequest): Promise<GenerationResult> {
  const request = await prepareVideo(input);
  return result(providerById('xai'), 'video', await xaiVideo(request));
}

/** Preserves the selected video model while its task waits in the queue. */
export async function prepareVideo(input: VideoRequest): Promise<VideoRequest & { model: string }> {
  const provider = validateVideoRequest(input);
  await requireCredentials(provider);
  return { ...input, prompt: input.prompt.trim(), model: input.model === undefined ? 'grok-imagine-video' : input.model.trim() };
}
