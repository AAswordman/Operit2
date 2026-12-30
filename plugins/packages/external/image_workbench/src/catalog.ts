import type { Provider, ProviderId, ImageRequest, VideoRequest, EditRequest } from './model';
import { providerName } from './lang.js';

export const PACKAGE_NAME = 'image_workbench';
export const PROVIDERS: Provider[] = [
  { id: 'openai', model: 'gpt-image-2', models: ['gpt-image-2.6-sunburst', 'gpt-image-2.6-flare', 'gpt-image-2.5-sunburst', 'gpt-image-2.5-flare'],
    apiKey: 'OPENAI_API_KEY', endpointKey: 'OPENAI_API_BASE_URL', endpoint: 'https://api.openai.com', modelList: 'models', maxCount: 10, options: ['size', 'count', 'quality'] },
  { id: 'gemini', model: 'gemini-nano-banana-3', models: ['gemini-3.1-flash-image', 'gemini-3-pro-image', 'gemini-2.5-flash-image'],
    apiKey: 'GEMINI_API_KEY', endpointKey: 'GEMINI_API_BASE_URL', endpoint: 'https://generativelanguage.googleapis.com', modelList: 'models', options: ['aspect_ratio', 'resolution', 'reference_images'] },
  { id: 'openrouter', model: 'bytedance-seed/seedream-4.5', models: ['openai/gpt-image-2.6-sunburst', 'google/gemini-nano-banana-3', 'black-forest-labs/flux.2-pro'],
    apiKey: 'OPENROUTER_API_KEY', endpointKey: 'OPENROUTER_API_BASE_URL', endpoint: 'https://openrouter.ai/api', modelList: 'images/models', maxCount: 10,
    options: ['aspect_ratio', 'resolution', 'quality', 'count', 'seed', 'reference_images'] },
  { id: 'qwen', model: 'qwen-image-2.0-pro', models: ['qwen-image-2.0', 'qwen-image-plus'],
    apiKey: 'DASHSCOPE_API_KEY', endpointKey: 'DASHSCOPE_API_BASE_URL', endpoint: 'https://dashscope.aliyuncs.com', maxCount: 6,
    options: ['size', 'count', 'negative_prompt', 'optimize_prompt', 'watermark'] },
  { id: 'siliconflow', model: 'Qwen/Qwen-Image', models: ['black-forest-labs/FLUX.1-schnell', 'black-forest-labs/FLUX.1-dev'],
    apiKey: 'SILICONFLOW_API_KEY', endpointKey: 'SILICONFLOW_API_BASE_URL', endpoint: 'https://api.siliconflow.com', modelList: 'models?type=image', maxCount: 4,
    options: ['size', 'count', 'negative_prompt', 'seed'] },
  { id: 'zhipu', model: 'glm-image', models: [], apiKey: 'ZHIPU_API_KEY', endpointKey: 'ZHIPU_API_BASE_URL', endpoint: 'https://open.bigmodel.cn', options: ['size'] },
  { id: 'xai', model: 'grok-imagine-image-2.0', models: ['grok-imagine-image'], apiKey: 'XAI_API_KEY', endpointKey: 'XAI_API_BASE_URL', endpoint: 'https://api.x.ai',
    modelList: 'models', options: ['aspect_ratio', 'resolution', 'quality', 'count'] },
  { id: 'minimax', model: 'image-01', models: [], apiKey: 'MINIMAX_API_KEY', endpointKey: 'MINIMAX_API_BASE_URL', endpoint: 'https://api.minimaxi.com', maxCount: 9,
    options: ['size', 'aspect_ratio', 'count', 'optimize_prompt', 'watermark', 'seed', 'reference_images'] },
  { id: 'nanobanana', model: 'nano-banana-pro', models: ['nano-banana'], apiKey: 'NANOBANANA_API_KEY', endpointKey: 'NANOBANANA_API_BASE_URL', endpoint: 'https://grsai.dakka.com.cn',
    options: ['aspect_ratio', 'resolution', 'reference_images'] },
];

/** Identifies adapters that require a separate public image host for local references. */
export function usesBeeimg(id: ProviderId): boolean {
  return id === 'minimax' || id === 'nanobanana';
}

/** Selects the synchronous DashScope protocol for the documented Image 2.0 series. */
export function qwenMultimodal(model: string): boolean {
  return /^qwen-image-2\.0(?:-pro)?(?:-\d{4}-\d{2}-\d{2})?$/.test(model);
}

/** Names the saved image model independently of video and API credentials. */
export function modelKey(provider: Provider): string {
  return `${provider.id.toUpperCase()}_IMAGE_MODEL`;
}

/** Rejects invalid image parts before a paid multipart submission. */
export function validateEdit(input: EditRequest): void {
  const { image, mask, ...options } = input;
  for (const key of Object.keys(options)) if (!['prompt', 'model', 'size', 'file_name'].includes(key)) throw new Error(`图片编辑不支持 ${key} 参数。`);
  validateImageRequest({ ...options, provider: 'openai' });
  if (typeof image !== 'string' || !/^\/[^\r\n]+\.(png|jpe?g|webp)$/i.test(image)) throw new Error('原图需要是 PNG、JPEG 或 WebP 的 VFS 文件。');
  if (mask !== undefined && (typeof mask !== 'string' || !/^\/[^\r\n]+\.png$/i.test(mask) || mask === image)) throw new Error('蒙版需要是独立的透明 PNG 文件。');
}

/** Resolves a provider by its exact public identifier. */
export function providerById(id: string): Provider {
  const provider = PROVIDERS.find(item => item.id === id);
  if (!provider) throw new Error(`未知生图方式：${id}`);
  return provider;
}

/** Rejects malformed shared strings and invalid output names before any paid request. */
function validateCommon(input: { prompt: string; model?: string; file_name?: string }): void {
  if (typeof input.prompt !== 'string' || !input.prompt.trim()) throw new Error('请填写提示词。');
  if (input.model !== undefined && (typeof input.model !== 'string' || !input.model.trim())) throw new Error('模型名称不能为空。');
  if (input.file_name !== undefined && (typeof input.file_name !== 'string' || !input.file_name.trim() || /[\\/:*?"<>|\r\n]/.test(input.file_name) || ['.', '..'].includes(input.file_name.trim()))) throw new Error('保存名称不能为空或包含目录与特殊字符。');
}

/** Validates shared input before any provider can issue a request or upload a file. */
export function validateImageRequest(input: ImageRequest): Provider {
  const provider = providerById(input.provider);
  validateCommon(input);
  const allowed = new Set<string>(['provider', 'prompt', 'model', 'file_name', ...provider.options]);
  for (const [key, value] of Object.entries(input)) {
    if (value !== undefined && !allowed.has(key)) throw new Error(`${providerName(provider.id)} 不支持参数 ${key}。`);
  }
  for (const key of ['size', 'aspect_ratio', 'resolution', 'negative_prompt'] as const) {
    if (input[key] !== undefined && (typeof input[key] !== 'string' || !input[key]!.trim())) throw new Error(`${key} 需要填写非空文字。`);
  }
  const limit = provider.id === 'qwen' && input.model && !qwenMultimodal(input.model) ? 4 : provider.maxCount;
  if (input.quality !== undefined && !['auto', 'low', 'medium', ...(provider.id === 'xai' ? [] : ['high'])].includes(input.quality)) throw new Error('所选服务不支持该画质。');
  if (provider.id === 'xai' && input.resolution && !['1k', '1.5k', '2k'].includes(input.resolution.toLowerCase())) throw new Error('xAI 图片分辨率应为 1K、1.5K 或 2K。');
  if (input.count !== undefined && (!Number.isSafeInteger(input.count) || input.count < 1 || (limit !== undefined && input.count > limit))) throw new Error('图片数量超出所选方式允许的范围。');
  if (input.seed !== undefined && !Number.isInteger(input.seed)) throw new Error('随机种子必须为整数。');
  for (const key of ['optimize_prompt', 'watermark'] as const) {
    if (input[key] !== undefined && typeof input[key] !== 'boolean') throw new Error(`${key} 必须是布尔值。`);
  }
  if (input.size !== undefined && !/^\d+x\d+$/.test(input.size)) throw new Error('尺寸格式应为 1024x1024。');
  if (input.reference_images !== undefined && (!Array.isArray(input.reference_images) || input.reference_images.some(uri => typeof uri !== 'string' || !uri.trim()))) throw new Error('参考图必须是非空 URL 或 VFS 路径的数组。');
  if (provider.id === 'gemini' && input.reference_images?.some(path => !path.startsWith('/'))) throw new Error('Gemini 参考图需要本地 VFS 路径。');
  return provider;
}

/** Applies the same validation boundary to workbench and assistant video requests. */
export function validateVideoRequest(input: VideoRequest): Provider {
  if (input.provider !== 'xai') throw new Error('当前只有 xAI 支持视频生成。');
  validateCommon(input);
  const allowed = new Set(['provider', 'prompt', 'model', 'file_name', 'aspect_ratio', 'resolution', 'duration', 'reference_image', 'reference_video']);
  for (const [key, value] of Object.entries(input)) if (value !== undefined && !allowed.has(key)) throw new Error(`视频生成不支持参数 ${key}。`);
  for (const key of ['aspect_ratio', 'resolution', 'reference_image', 'reference_video'] as const) if (input[key] !== undefined && (typeof input[key] !== 'string' || !input[key]!.trim())) throw new Error(`${key} 需要填写非空文字。`);
  if (input.reference_image && input.reference_video) throw new Error('参考图片和参考视频只能选择一种。');
  if (input.reference_video && !/^https?:\/\//.test(input.reference_video)) throw new Error('参考视频需要填写公网 URL。');
  return providerById(input.provider);
}

/** Converts visible form values to the same typed request accepted by AI tool calls. */
export function imageRequestFromFields(provider: ProviderId, prompt: string, fields: Record<string, string>): ImageRequest {
  const request: Record<string, unknown> = { provider, prompt };
  for (const [key, value] of Object.entries(fields)) {
    if (!value.trim()) continue;
    if (key === 'count' || key === 'seed') request[key] = Number(value);
    else if (key === 'optimize_prompt' || key === 'watermark') {
      if (value !== 'true' && value !== 'false') throw new Error(`${key} 请选择开启或关闭。`);
      request[key] = value === 'true';
    } else if (key === 'reference_images') request[key] = value.split('\n').map(uri => uri.trim()).filter(Boolean);
    else request[key] = value.trim();
  }
  const typed = request as unknown as ImageRequest;
  validateImageRequest(typed);
  return typed;
}
