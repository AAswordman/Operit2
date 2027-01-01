import type { ComposeDslContext } from "../../../../types/v201/compose-dsl";
import { chunkSize, maxBase64, maxBytes, mimeTypes, natural, text, type DocumentInfo } from "./protocol";

type Location = { address: string; remote: boolean; identity: string };
type Revision = { bytes: number; checks: string[] };

/** Uses one size limit during selection, opening and staging. */
export function sizeLimitError(bytes: number, locale: string) {
  const size = (bytes / 1024 / 1024).toFixed(1);
  const limit = maxBytes / 1024 / 1024;
  return locale.startsWith("ru") ? `Размер документа ${size} МиБ превышает лимит ${limit} МиБ.` : locale.startsWith("zh")
    ? `文档大小为 ${size} MiB，超过 ${limit} MiB 限制。`
    : `The document is ${size} MiB and exceeds the ${limit} MiB limit.`;
}

/** Keeps the physical source pinned through verification and commit. */
export function documentStorage(info: DocumentInfo, locale: string, saveFile: ComposeDslContext["saveFile"]) {
  let source: Location;
  let workingPath: string;
  const staging = `${OPERIT_CLEAN_ON_EXIT_DIR}/${info.id}-save.${info.format}`;
  let candidate: Revision | undefined;
  let active = true;
  let original: Revision | undefined;
  let pending: { size: number; length: number; revision: Revision; exportParts?: string[] } | undefined;
  let writing = false;

  /** Enforces the editor budget both before reading and after a concurrent change. */
  function checkSize(bytes: number): void {
    if (!Number.isSafeInteger(bytes) || bytes < 0) throw new Error("Invalid document size");
    if (bytes <= maxBytes) return;
    throw new Error(sizeLimitError(bytes, locale));
  }

  /** Uses the host's chunked transfer between the owner and this editor's temporary copy. */
  async function transfer(source: string, destination: string): Promise<void> {
    const result = await Tools.Files.copy(source, destination, false);
    if (!result.successful) throw new Error(result.details || "Office file transfer failed");
  }

  /** Checks metadata before the first allocation and downloads remote files only to the temporary VFS. */
  async function readWorkingCopy(): Promise<Revision> {
    const metadata = await Tools.Files.info(source.address);
    if (!active || !metadata.exists || metadata.fileType === "directory") throw new Error("Document unavailable");
    checkSize(metadata.size);
    if (!metadata.size) throw new Error(locale.startsWith("zh") ? "文档为空，请检查文件。" : "The document is empty.");
    if (source.remote) await transfer(source.address, workingPath);
    return { bytes: metadata.size, checks: [] };
  }

  /** Reads a single Base64-aligned VFS range and records its change checksum independently. */
  async function readBlock(revision: Revision, start: number): Promise<string> {
    const offset = start / 4 * 3;
    if (!active || start % chunkSize || offset >= revision.bytes) throw new Error("Invalid file chunk");
    const length = Math.min(chunkSize / 4 * 3, revision.bytes - offset);
    const data = await toolCall("__fs_read_chunk", { source_path: workingPath, offset, length });
    if (!active || data.totalSize !== revision.bytes || data.contentBase64?.length !== Math.ceil(length / 3) * 4) {
      throw new Error(`Could not read ${info.name}: ${data.details || "File changed or incomplete range"}`);
    }
    revision.checks[start / chunkSize] = CryptoJS.binary.md5(data.contentBase64);
    return data.contentBase64;
  }

  /** Rejects missing reads and external changes before publishing the staged file. */
  async function verifySource(base: Revision) {
    const current = await readWorkingCopy();
    const changed = new Error(locale.startsWith("zh")
      ? "文件已在编辑器外被修改，保存已停止。当前改动仍保留在标签页中，请先核对两个版本。"
      : "The file changed outside this editor. Save stopped. Your edits remain in this tab. Compare both versions before closing.");
    if (current.bytes !== base.bytes) throw changed;
    for (let i = 0; i < Math.ceil(current.bytes / (chunkSize / 4 * 3)); i++) {
      await readBlock(current, i * chunkSize);
      if (current.checks[i] !== base.checks[i]) throw changed;
    }
  }

  return {
    /** Separates the address used for I/O from the identity shared by replicas. */
    async open() {
      source = await toolCall("__fs_resolve", { path: info.path });
      workingPath = source.remote ? `${OPERIT_CLEAN_ON_EXIT_DIR}/${info.id}.${info.format}` : source.address;
      original = await readWorkingCopy();
      return { identity: source.identity, byteLength: original.bytes, length: Math.ceil(original.bytes / 3) * 4, chunkSize };
    },
    /** Invalidates any pending publication when its tab closes. */
    close() {
      active = false;
      original = candidate = undefined;
      pending = undefined;
    },
    /** Stages an on-disk revision for verification against another editor's save receipt. */
    async inspectVersion() {
      if (writing || info.saveAs || !active) throw new Error("Cannot inspect this document");
      candidate = await readWorkingCopy();
      return candidate.bytes;
    },
    /** Accepts the exact verified bytes as the baseline for the next conflict check. */
    acceptVersion(verified: unknown) {
      if (verified === true && candidate !== undefined) original = candidate;
      candidate = undefined;
      return true;
    },
    /** Reads the revision under inspection. */
    readPart(offset: unknown) {
      const start = natural(offset, "file offset");
      const data = candidate ?? original;
      if (!data) throw new Error("Invalid file chunk");
      return readBlock(data, start);
    },
    /** Reserves the declared size for one export. */
    beginSave(length: unknown) {
      const size = natural(length, "save length");
      if (!active || !original || writing || size === 0 || size > maxBase64 || size % 4 !== 0) throw new Error("Invalid save length or save in progress");
      pending = { size, length: 0, revision: { bytes: 0, checks: [] }, exportParts: info.saveAs ? [] : undefined };
      return true;
    },
    /** Writes each piece to a separate staging file, retaining only change checksums. */
    async appendSave(value: unknown) {
      const part = text(value, "file chunk", chunkSize);
      if (!active || writing || !pending || !part || part.length !== Math.min(chunkSize, pending.size - pending.length)
          || !/^[A-Za-z0-9+/]+={0,2}$/.test(part) || (part.endsWith("=") && pending.length + part.length < pending.size)) throw new Error("Invalid save chunk");
      const batch = pending;
      const size = batch.revision.bytes + part.length / 4 * 3 - (part.endsWith("==") ? 2 : part.endsWith("=") ? 1 : 0);
      checkSize(size);
      writing = true;
      try {
        if (batch.exportParts) batch.exportParts.push(part);
        else {
          const result = await Tools.Files.writeBinary(staging, part, batch.length > 0);
          if (!result.successful) throw new Error(result.details || "Could not stage Office document");
          batch.revision.checks.push(CryptoJS.binary.md5(part));
        }
        batch.length += part.length;
        batch.revision.bytes = size;
        return true;
      } finally { writing = false; }
    },
    /** Publishes only a complete save after comparing the live source with the opened revision. */
    async commitSave() {
      if (!active || !pending || writing || pending.length !== pending.size || !original) throw new Error("Incomplete save");
      const batch = pending;
      pending = undefined;
      writing = true;
      try {
        if (batch.exportParts) {
          const result = await saveFile({ suggestedName: info.name, extensions: [info.format],
            mimeType: mimeTypes[info.format], contentBase64: batch.exportParts.join("") });
          return !result.cancelled;
        }
        await verifySource(original);
        if (!active) throw new Error("Document closed");
        await transfer(staging, source.address);
        original = batch.revision;
        return true;
      } finally { writing = false; }
    },
  };
}
