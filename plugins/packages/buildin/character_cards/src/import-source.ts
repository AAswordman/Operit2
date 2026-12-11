import type { CharacterFormat, DomainInput } from "./api";
import { base64Bytes, extractTavernJsonFromPng, utf8Text } from "./png-card";
import { MAX_AVATAR_BYTES } from "./image-source";

/** Selects pasted JSON or a VFS file path without treating malformed JSON as a path. */
export type ImportSource = { kind: "inline"; content: string } | { kind: "file"; path: string };

/** Classifies one import argument by its leading JSON token; everything else is a file path. */
export function parseImportSource(raw: string): ImportSource {
  const trimmed = raw.trim();
  if (trimmed === "") throw new Error("import requires JSON content or a file path");
  if (trimmed.startsWith("{") || trimmed.startsWith("[")) return { kind: "inline", content: trimmed };
  return { kind: "file", path: trimmed };
}

/** Reads a file-backed import through the shared VFS API. */
export async function readImportSource(source: ImportSource): Promise<string> {
  if (source.kind === "inline") return source.content;
  const file = await Tools.Files.read(source.path);
  const content = file.content.replace(/^\uFEFF/, "");
  if (content.trim() === "") throw new Error(`import file is empty: ${source.path}`);
  return content;
}
/** Detects PNG by its signature and carries its bytes to the canonical importer as the avatar. */
export async function readCharacterImport(source: ImportSource, format: CharacterFormat): Promise<DomainInput<"character.import">> {
  if (source.kind === "inline") return { format, content: source.content };
  const file = await Tools.Files.readBinary(source.path);
  const bytes = base64Bytes(file.contentBase64);
  if (bytes[0] === 0x89 && bytes[1] === 0x50 && bytes[2] === 0x4e && bytes[3] === 0x47) {
    if (bytes.length > MAX_AVATAR_BYTES) throw new Error("PNG character card exceeds 8 MB");
    return { format: "tavern", content: extractTavernJsonFromPng(bytes), avatarBase64: file.contentBase64 };
  }
  return { format, content: utf8Text(bytes).replace(/^\uFEFF/, "") };
}
