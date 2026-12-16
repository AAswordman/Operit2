import { apiKey, endpoint, imageMime, request, saveBase64, saveRemote } from './shared';
import type { ProviderResult, ResolvedImageRequest } from './shared';
import type { EditRequest } from '../model';

interface ImagesResponse { data?: { b64_json?: string; url?: string }[] }

/** Uses the same configured API root for both image operations. */
function imagesUrl(operation: 'generations' | 'edits'): Promise<string> {
  return endpoint('OPENAI_API_BASE_URL', 'https://api.openai.com', '/v1', `images/${operation}`);
}

/** Generates through the OpenAI image schema and saves the response's explicit encoding. */
export async function generateImage(input: ResolvedImageRequest): Promise<ProviderResult> {
  const response = await request<ImagesResponse>(await imagesUrl('generations'), await apiKey('OPENAI_API_KEY'), { model: input.model, prompt: input.prompt, ...(input.size ? { size: input.size } : {}) });
  return saveOutput(input, response);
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

/** Saves a new version without modifying the source image. */
async function saveOutput(input: { model: string; prompt: string; file_name?: string }, response: ImagesResponse): Promise<ProviderResult> {
  const item = response.data?.[0];
  if (!item || (!item.b64_json && !item.url)) throw new Error('OpenAI 响应需要至少包含一种图片编码：b64_json 或 url。');
  const file = item.b64_json ? await saveBase64('openai', item.b64_json, 'png', input.file_name) : await saveRemote('openai', item.url!, 'png', input.file_name);
  return { prompt: input.prompt, model: input.model, files: [file] };
}
