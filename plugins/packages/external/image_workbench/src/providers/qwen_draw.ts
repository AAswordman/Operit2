import { qwenMultimodal } from '../catalog';
import { apiKey, endpoint, poll, request, requiredString, saveRemote } from './shared';
import type { ProviderResult, ResolvedImageRequest, SavedFile } from './shared';

interface Task { output?: { task_id?: string; task_status?: string; results?: { url?: string }[] }; message?: string }

/** Uses the declared DashScope model protocol and submits exactly once. */
export async function generateImage(input: ResolvedImageRequest): Promise<ProviderResult> {
  const key = await apiKey('DASHSCOPE_API_KEY');
  const parameters = { n: input.count === undefined ? 1 : input.count, ...(input.size ? { size: input.size.replace('x', '*') } : {}), ...(input.negative_prompt ? { negative_prompt: input.negative_prompt } : {}), ...(input.optimize_prompt === undefined ? {} : { prompt_extend: input.optimize_prompt }), ...(input.watermark === undefined ? {} : { watermark: input.watermark }) };
  if (qwenMultimodal(input.model)) {
    const url = await endpoint('qwen', 'services/aigc/multimodal-generation/generation');
    const response = await request<{ output?: { choices?: { message: { content: { image?: string }[] } }[] } }>(url, key, {
      model: input.model, input: { messages: [{ role: 'user', content: [{ text: input.prompt }] }] }, parameters,
    });
    const images = response.output?.choices?.flatMap(choice => choice.message.content).filter(part => part.image);
    if (!images?.length) throw new Error('通义千问未返回生成图片。');
    const files: SavedFile[] = [];
    for (const part of images) files.push(await saveRemote('qwen', requiredString(part.image, '图片 URL'), 'png', input.file_name));
    return { model: input.model, prompt: input.prompt, files };
  }
  const url = await endpoint('qwen', 'services/aigc/text2image/image-synthesis');
  const created = await request<Task>(url, key, { model: input.model, input: { prompt: input.prompt }, parameters }, { 'X-DashScope-Async': 'enable' });
  const id = requiredString(created.output?.task_id, 'task_id');
  const taskUrl = url.slice(0, -'services/aigc/text2image/image-synthesis'.length) + `tasks/${encodeURIComponent(id)}`;
  const completed = await poll(() => request<Task>(taskUrl, key), value => {
    switch (value.output?.task_status) {
      case 'SUCCEEDED': return 'done';
      case 'PENDING': case 'RUNNING': return 'pending';
      default: throw new Error(`通义千问生成任务失败：${JSON.stringify(value)}`);
    }
  }, 2000);
  const results = completed.output?.results;
  if (!Array.isArray(results) || results.length === 0) throw new Error('通义千问未返回生成图片。');
  const files: SavedFile[] = [];
  for (const image of results) files.push(await saveRemote('qwen', requiredString(image.url, '图片 URL'), 'png', input.file_name));
  return { prompt: input.prompt, model: input.model, files };
}
