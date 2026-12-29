import { apiKey, endpoint, request, requiredString, saveRemote } from './shared';
import type { ProviderResult, ResolvedImageRequest } from './shared';

/** Uses SiliconFlow's image_size and batch_size fields and downloads every result. */
export async function generateImage(input: ResolvedImageRequest): Promise<ProviderResult> {
  const response = await request<{ images?: { url: string }[] }>(await endpoint('siliconflow', 'images/generations'), await apiKey('SILICONFLOW_API_KEY'), {
    model: input.model, prompt: input.prompt, image_size: input.size ?? '1024x1024',
    batch_size: input.count, seed: input.seed, negative_prompt: input.negative_prompt,
  });
  if (!response.images?.length) throw new Error('SiliconFlow 未返回图片。');
  const files = [];
  for (const image of response.images) files.push(await saveRemote('siliconflow', requiredString(image.url, '图片 URL'), 'png', input.file_name));
  return { model: input.model, prompt: input.prompt, files };
}
