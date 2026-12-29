import { apiKey, dataUrl, endpoint, imageExtension, imageMime, request, saveBase64, saveRemote } from './shared';
import type { ProviderResult, ResolvedImageRequest } from './shared';
import type { EditRequest } from '../model';

interface ImagesResponse { data?: { b64_json?: string; url?: string; media_type?: string }[] }

/** Uses the same configured API root for both image operations. */
function imagesUrl(operation: 'generations' | 'edits'): Promise<string> {
  return endpoint('openai', `images/${operation}`);
}

/** Generates through the OpenAI image schema and saves the response's explicit encoding. */
export async function generateImage(input: ResolvedImageRequest): Promise<ProviderResult> {
  const response = await request<ImagesResponse>(await imagesUrl('generations'), await apiKey('OPENAI_API_KEY'), { model: input.model, prompt: input.prompt, size: input.size, n: input.count, quality: input.quality });
  return saveOutput(input, response);
}

/** Calls OpenRouter's dedicated Images API, including models unavailable in chat completions. */
export async function generateOpenRouter(input: ResolvedImageRequest): Promise<ProviderResult> {
  const references = [];
  for (const uri of input.reference_images ?? []) references.push({ type: 'image_url', image_url: { url: await dataUrl(uri) } });
  const response = await request<ImagesResponse>(await endpoint('openrouter', 'images'), await apiKey('OPENROUTER_API_KEY'), {
    model: input.model, prompt: input.prompt, aspect_ratio: input.aspect_ratio, resolution: input.resolution,
    quality: input.quality, seed: input.seed, n: input.count, response_format: 'b64_json',
    ...(references.length ? { input_references: references } : {}),
  });
  return saveOutput(input, response, 'openrouter');
}

/** Uploads the source and optional alpha mask directly to the configured image service. */
export async function editImage(input: EditRequest & { model: string }): Promise<ProviderResult> {
  const files = [{ field_name: 'image', file_path: input.image, content_type: imageMime(input.image) }];
  if (input.mask) files.push({ field_name: 'mask', file_path: input.mask, content_type: 'image/png' });
  const response = await toolCall('multipart_request', {
    url: await imagesUrl('edits'), method: 'POST', read_timeout: 600, use_cookies: false,
    headers: JSON.stringify({ Authorization: `Bearer ${await apiKey('OPENAI_API_KEY')}`, Accept: 'application/json' }),
    form_data: JSON.stringify({ model: input.model, prompt: input.prompt, size: input.size }),
    files: JSON.stringify(files),
  });
  if (response.statusCode < 200 || response.statusCode >= 300) throw new Error(`图片编辑失败（HTTP ${response.statusCode}）：${response.content}`);
  return saveOutput(input, JSON.parse(response.content));
}

/** Saves all images returned by the Images API, preserving the declared output format. */
async function saveOutput(input: { model: string; prompt: string; file_name?: string }, response: ImagesResponse, provider: 'openai' | 'openrouter' = 'openai'): Promise<ProviderResult> {
  if (!response.data?.length || response.data.some(item => !item?.b64_json && !item?.url)) throw new Error('Images API 响应需要至少包含一种图片编码：b64_json 或 url。');
  const files = [];
  for (const item of response.data) {
    const extension = item.media_type ? imageExtension(item.media_type) : 'png';
    files.push(item.b64_json ? await saveBase64(provider, item.b64_json, extension, input.file_name)
      : await saveRemote(provider, item.url!, extension, input.file_name));
  }
  return { prompt: input.prompt, model: input.model, files };
}
