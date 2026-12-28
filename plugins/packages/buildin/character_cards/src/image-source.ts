import type { ComposePickedFile } from "../../../../types/v201/compose-dsl";
import { uuid } from "./identity";

export const MAX_AVATAR_BYTES = 8 * 1024 * 1024;

/** Reads the explicitly selected file, data URI or HTTP image through shared host services. */
export async function imageBytes(uri: string): Promise<string> {
  const inline = /^data:image\/[^;,]+;base64,(.+)$/.exec(uri);
  if (inline !== null) return inline[1];
  if (/^https?:\/\//i.test(uri)) {
    const response = await Tools.Net.http({ url: uri, method: "GET", responseType: "arraybuffer", validateStatus: true });
    if (typeof response.contentBase64 !== "string") throw new Error("头像请求未返回图片内容：" + uri);
    return response.contentBase64;
  }
  return (await Tools.Files.readBinary(uri)).contentBase64;
}

/** Stores the exact selected image in shared plugin data, independent of picker lifetime. */
export async function saveAvatar(contentBase64: string): Promise<string> {
  const directory = ToolPkg.getSpaceDataDir().replace(/\/$/, "") + "/avatars";
  const created = await Tools.Files.mkdir(directory, true); if (!created.successful) throw new Error(created.details);
  const uri = directory + "/" + uuid() + ".image";
  const written = await Tools.Files.writeBinary(uri, contentBase64);
  if (!written.successful) throw new Error(written.details);
  return uri;
}

/** Validates picker-supplied bytes before the plugin stores its own avatar file. */
export function readAvatarImport(file: Pick<ComposePickedFile, "contentBase64" | "size">, layer: "avatar" | "avatar-frame" = "avatar"): string {
  if (!Number.isSafeInteger(file.size) || file.size < 0) throw new Error("头像图片大小无效");
  if (file.size > MAX_AVATAR_BYTES) throw new Error("头像图片不能超过 8 MB");
  const b = file.contentBase64;
  if (typeof b !== "string") throw new Error("选择器没有返回头像图片内容");
  const padding = b.endsWith("==") ? 2 : b.endsWith("=") ? 1 : 0;
  if (b.length % 4 !== 0 || b.length / 4 * 3 - padding !== file.size
    || !/^[A-Za-z0-9+/]*={0,2}$/.test(b)) throw new Error("头像图片内容不完整");
  if (b.startsWith("iVBOR") || b.startsWith("R0lGOD") || b.startsWith("UklGR")) return b;
  if (layer === "avatar-frame") throw new Error("请选择 GIF、WebP 或 PNG 头像框");
  if (b.startsWith("/9j/") || b.startsWith("Qk")) return b;
  throw new Error("请选择 PNG、JPEG、GIF、WebP 或 BMP 图片");
}
