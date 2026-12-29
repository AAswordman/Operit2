import { apiKey, endpoint, imageExtension, imageMime, request, requiredString, saveBase64 } from './shared';
import type { ProviderResult, ResolvedImageRequest } from './shared';

interface Candidate {
  content?: { parts?: { thought?: boolean; inlineData?: { mimeType: string; data: string } }[] };
  finishReason?: string;
}

/** Sends local references directly to Gemini and stores only final image parts. */
export async function generateImage(input: ResolvedImageRequest): Promise<ProviderResult> {
  const parts: unknown[] = [{ text: input.prompt }];
  for (const path of input.reference_images ?? []) {
    const mimeType = imageMime(path);
    const data = requiredString((await Tools.Files.readBinary(path)).contentBase64, '参考图片内容');
    parts.push({ inlineData: { mimeType, data } });
  }
  const url = await endpoint('gemini', `models/${encodeURIComponent(input.model)}:generateContent`);
  const result = await request<{ candidates?: Candidate[]; promptFeedback?: { blockReason?: string } }>(url, null, {
    contents: [{ role: 'user', parts }],
    generationConfig: { responseModalities: ['IMAGE'], imageConfig: { aspectRatio: input.aspect_ratio, imageSize: input.resolution } },
  }, { 'x-goog-api-key': await apiKey('GEMINI_API_KEY') });
  const files = [];
  for (const candidate of result.candidates ?? []) {
    for (const part of candidate.content?.parts ?? []) {
      if (part.thought || !part.inlineData) continue;
      const { data, mimeType } = part.inlineData;
      files.push(await saveBase64('gemini', data, imageExtension(mimeType), input.file_name));
    }
  }
  if (!files.length) throw new Error(`Gemini 未返回图片。${result.promptFeedback?.blockReason ?? result.candidates?.[0]?.finishReason ?? ''}`);
  return { model: input.model, prompt: input.prompt, files };
}
