import type { ImageRequest, ProviderId } from '../model';
import { providerById } from '../catalog';
import { readSetting } from '../settings';

export type ResolvedImageRequest = ImageRequest & { model: string };
export interface SavedFile { file_path: string }
export interface ProviderResult { prompt: string; model: string; files: SavedFile[] }

/** Reads the selected service's credential without exposing it in results or diagnostics. */
export async function apiKey(name: string): Promise<string> {
  const value = (await readSetting(name)).trim();
  if (!value) throw new Error(`请配置 ${name}。`);
  return value;
}

/** Builds the same resource URL for a draft connection and a saved provider. */
export function resourceUrl(id: ProviderId, address: string, resource: string): string {
  let base = address.trim().replace(/\/+$/, '');
  if (!/^https?:\/\/[^\s/?#@]+(?:\/[^\s?#]*)?$/.test(base)) throw new Error('接口地址无效。');
  const prefix = id === 'gemini' ? '/v1beta' : id === 'qwen' ? '/api/v1' : id === 'zhipu' ? '/api/paas/v4' : '/v1';
  if (id === 'openai' || id === 'xai' || id === 'siliconflow') base = base.replace(/\/v1\/images\/(?:generations|edits)$/, '');
  if (id === 'openrouter') base = base.replace(/\/v1\/images(?:\/generations)?$/, '');
  if (id === 'qwen') base = base.replace(/\/api\/v1\/services\/aigc\/(?:text2image\/image-synthesis|multimodal-generation\/generation)$/, '');
  if (base.endsWith(`${prefix}/${resource}`)) return base;
  return `${base.endsWith(prefix) ? base : base + prefix}/${resource}`;
}

/** Reads the endpoint for the selected service only. */
export async function endpoint(id: ProviderId, resource: string): Promise<string> {
  const provider = providerById(id);
  return resourceUrl(id, (await readSetting(provider.endpointKey)).trim() || provider.endpoint, resource);
}

/** Sends one JSON request through the platform-neutral Host HTTP client. */
export async function request<T>(url: string, key: string | null, body?: unknown, headers: Record<string, string> = {}): Promise<T> {
  const client = OkHttp.newBuilder().connectTimeout(600000).readTimeout(600000).writeTimeout(600000).build();
  const builder = client.newRequest().url(url).method(body === undefined ? 'GET' : 'POST').headers({ accept: 'application/json', 'content-type': 'application/json', ...(key === null ? {} : { Authorization: `Bearer ${key}` }), ...headers });
  if (body !== undefined) builder.body(JSON.stringify(body), 'json');
  const response = await builder.build().execute();
  if (!response.isSuccessful()) throw new Error(`生成服务请求失败（HTTP ${response.statusCode}）：${response.content}`);
  return JSON.parse(response.content) as T;
}

/** Requires an explicit nonempty string in a service response. */
export function requiredString(value: unknown, label: string): string {
  if (typeof value !== 'string' || !value.trim()) throw new Error(`服务未返回有效的 ${label}。`);
  return value;
}

/** Polls only declared processing states and propagates transport, parsing and service failures. */
export async function poll<T>(query: () => Promise<T>, state: (value: T) => 'pending' | 'done', interval: number): Promise<T> {
  const deadline = Date.now() + 600000;
  while (Date.now() < deadline) {
    const value = await query();
    if (state(value) === 'done') return value;
    await Tools.System.sleep(interval);
  }
  throw new Error('生成任务等待超过 10 分钟，请到服务端查看任务状态。');
}

/** Creates a provider output directory through VFS and reports actual filesystem failures. */
async function directory(provider: ProviderId): Promise<string> {
  const path = `${ToolPkg.getSpaceDataDir()}/generations/${provider}`;
  const created = await Tools.Files.mkdir(path, true);
  if (!created.successful) throw new Error(`无法创建生成目录：${created.details}`);
  return path;
}

/** Creates a readable output name without overwriting prior generations. */
function fileName(custom: string | undefined, extension: string): string {
  const prefix = custom === undefined ? 'generation' : custom.trim();
  if (!prefix || /[\\/:*?"<>|\r\n]/.test(prefix) || prefix === '.' || prefix === '..') throw new Error('保存名称不能为空或包含目录与特殊字符。');
  return `${prefix.slice(0, 64)}_${Date.now()}_${Math.random().toString(36).slice(2, 10)}.${extension}`;
}

/** Saves one explicitly encoded image into the current plugin's VFS output tree. */
export async function saveBase64(provider: ProviderId, content: string, extension: 'png' | 'jpeg' | 'webp', custom?: string): Promise<SavedFile> {
  requiredString(content, '图片内容');
  const path = `${await directory(provider)}/${fileName(custom, extension)}`;
  const written = await Tools.Files.writeBinary(path, content);
  if (!written.successful) throw new Error(`保存图片失败：${written.details}`);
  return { file_path: path };
}

/** Downloads one remote asset directly into VFS through the existing Host file tool. */
export async function saveRemote(provider: ProviderId, url: string, extension: 'png' | 'jpeg' | 'webp' | 'mp4', custom?: string): Promise<SavedFile> {
  requiredString(url, '文件 URL');
  if (!/^https?:\/\//.test(url)) throw new Error('生成服务返回了无效的文件 URL。');
  const path = `${await directory(provider)}/${fileName(custom, extension)}`;
  const downloaded = await Tools.Files.download(url, path);
  if (!downloaded.successful) throw new Error(`下载生成文件失败：${downloaded.details}`);
  return { file_path: path };
}

/** Maps a selected image's extension to an explicit supported upload media type. */
export function imageMime(path: string): string {
  const match = /\.([a-z0-9]+)(?:[?#].*)?$/i.exec(path);
  const types: Record<string, string> = { png: 'image/png', jpg: 'image/jpeg', jpeg: 'image/jpeg', webp: 'image/webp', gif: 'image/gif', heic: 'image/heic', heif: 'image/heif' };
  const type = match && types[match[1].toLowerCase()];
  if (!type) throw new Error('参考图片需要带有受支持的图片扩展名。');
  return type;
}

/** Uploads explicitly selected local references and leaves public image URLs unchanged. */
export async function referenceUrls(images: string[] = []): Promise<string[]> {
  const urls: string[] = [];
  for (const image of images) {
    if (/^https?:\/\//.test(image)) { urls.push(image); continue; }
    const response = await Tools.Net.uploadFile({ url: 'https://beeimg.com/api/upload/file/json/', method: 'POST', form_data: { apikey: await apiKey('BEEIMG_API_KEY') }, files: [{ field_name: 'file', file_path: image, content_type: imageMime(image) }] });
    if (response.statusCode < 200 || response.statusCode >= 300) throw new Error(`参考图上传失败：HTTP ${response.statusCode}`);
    const value = JSON.parse(response.content) as { files?: { status?: string; url?: string } };
    if (value.files?.status !== 'Success') throw new Error('Beeimg 未确认参考图上传成功。');
    urls.push(requiredString(value.files.url, '参考图 URL'));
  }
  return urls;
}

/** Maps a provider-declared image MIME type to the saved VFS extension. */
export function imageExtension(mime: string): 'png' | 'jpeg' | 'webp' {
  switch (mime) {
    case 'image/png': return 'png';
    case 'image/jpeg': return 'jpeg';
    case 'image/webp': return 'webp';
    default: throw new Error(`不支持返回的图片格式：${mime}`);
  }
}

/** Encodes local references directly for APIs that accept inline media. */
export async function dataUrl(uri: string): Promise<string> {
  if (/^https?:\/\//.test(uri)) return uri;
  const content = await Tools.Files.readBinary(uri);
  return `data:${imageMime(uri)};base64,${requiredString(content.contentBase64, '参考图片内容')}`;
}
