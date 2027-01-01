import { copyStorageRange, recoverRuntimeStorageCompaction } from './runtime_storage_compaction.js';

export {};
interface SyncFile { getSize(): number; read(buffer: Uint8Array, options: { at: number }): number; write(buffer: Uint8Array, options: { at: number }): number; flush(): void; truncate(length: number): void; close(): void; }
interface FileHandle { kind: 'file'; name: string; createSyncAccessHandle(): Promise<SyncFile>; getFile(): Promise<File>; createWritable(): Promise<FileSystemWritableFileStream>; }
interface Directory { kind: 'directory'; name: string; getDirectoryHandle(name: string, options?: { create?: boolean }): Promise<Directory>; getFileHandle(name: string, options?: { create?: boolean }): Promise<FileHandle>; removeEntry(name: string, options?: { recursive?: boolean }): Promise<void>; entries(): AsyncIterableIterator<[string, Directory | FileHandle]>; }
interface Source { file: FileHandle; handle: SyncFile; }
interface Archive extends Source { name: string; identityId: string; sealed: boolean; expected: number | null; reference?: string; closed?: boolean; }
interface Manifest { layout: string; files: { path: string; byteLength: number; sha256: string }[]; metadata: unknown; }
interface WasmModule { default(options: { module_or_path: URL }): Promise<{ memory: WebAssembly.Memory }>; operitDataRescue(request: string): string; }
interface Journal { id: string; identityId: string; manifest: Manifest; baseSize: number; modifiedAt: number; }
interface SnapshotContract { layout: string; secretPath: string; secretKeys: string[]; }
interface Identity { id: string; name: string; }
interface RuntimeExtent { offset: number; byteLength: number; modifiedAt: number; }
interface RuntimeIndex { version?: number; records: [string, RuntimeExtent][]; }
interface PackedStorage { indexFile: FileHandle; dataFile: FileHandle; index: RuntimeIndex; dataSize: number; }
const bootstrapKey = 'operit2.client.runtime.local_storage';
const identityPattern = /^identity-[a-z0-9-]+$/;
const runtimeStoragePrefix = 'operit2.runtime.';
const indexName = 'operit_runtime_storage.index';
const dataName = 'operit_runtime_storage.data';
const preparedName = 'identity-prepared';
const scope = globalThis as typeof globalThis & { __operitHost?: object; postMessage(value: unknown): void };
const encoder = new TextEncoder();
const decoder = new TextDecoder('utf-8', { fatal: true });
const metadataLimit = 16 * 1024 * 1024;
const sources = new Map<string, { source: Source; extent: Pick<RuntimeExtent, "offset" | "byteLength"> }>();
const staged = new Map<string, Source>();
const archives = new Map<string, Archive>();
const removedArchives: string[] = [];
let root: Directory;
let maintenance: Directory;
let snapshotData: SyncFile | null = null;
let snapshotSecrets: SyncFile | null = null;
let contract: SnapshotContract;
let snapshotName: string | null = null;
let wasm: WasmModule;
let startupLocal: Record<string, string> = {};
let nextArchive: Archive | null = null;
let preparedId: string | null = null;
let publication: Journal | null = null;
let journalStarted = false;
let publicationReady = false;
let requestIdentity: string | null = null;
let readingStaged = false;
let queue = Promise.resolve();
let ready: Promise<void> | null = null;

interface Progress { phase: string; completed: number; total: number | null; unit: string; }
let progressRequest = 0;
let lastProgressPhase = '';
let lastProgressTime = 0;

/** Sends measured work while synchronous WASM still owns the worker queue. */
function reportProgress(progress: Progress): void {
  const now = performance.now();
  if (progress.phase === lastProgressPhase && progress.completed !== progress.total && now - lastProgressTime < 50) return;
  lastProgressPhase = progress.phase;
  lastProgressTime = now;
  scope.postMessage({ id: progressRequest, progress });
}

/** Advances one stage only after the corresponding storage operation completes. */
function advance(progress: Progress, amount: number): void {
  progress.completed += amount;
  reportProgress(progress);
}

/** Rejects traversal and ambiguous logical resource names. */
function segments(path: string): string[] {
  const parts = path.split('/');
  if (parts.some(part => part.length === 0 || part === '.' || part === '..' || /[\\:\0]/.test(part))) throw new Error(`Invalid rescue path: ${path}`);
  return parts;
}

/** Opens one OPFS resource without interpreting application records. */
async function resource(base: Directory, path: string, create: boolean): Promise<FileHandle> {
  const parts = segments(path);
  let directory = base;
  for (const part of parts.slice(0, -1)) directory = await directory.getDirectoryHandle(part, { create });
  return directory.getFileHandle(parts[parts.length - 1], { create });
}

/** Reads one bounded sync-access range. */
function read(source: Source, offset: number, count: number): Uint8Array {
  if (!Number.isSafeInteger(offset) || offset < 0 || count < 0 || count > 65536) throw new Error('Invalid rescue read range');
  const bytes = new Uint8Array(count);
  return bytes.subarray(0, source.handle.read(bytes, { at: offset }));
}

/** Writes a complete range and rejects partial persistence. */
function write(handle: SyncFile, offset: number, bytes: Uint8Array): void {
  if (handle.write(bytes, { at: offset }) !== bytes.byteLength) throw new Error('Incomplete OPFS maintenance write');
}

/** Reads one optional OPFS entry without treating storage failures as absence. */
async function optionalEntry<T>(open: () => Promise<T>): Promise<T | null> {
  try { return await open(); }
  catch (error) {
    if (error instanceof DOMException && error.name === 'NotFoundError') return null;
    throw error;
  }
}

/** Reads the identity catalog without opening a runtime. */
function identityCatalog(): { identities: Identity[]; activeIdentityId: string | null } {
  const encoded = startupLocal[bootstrapKey];
  if (encoded === undefined) return { identities: [], activeIdentityId: null };
  const config = JSON.parse(encoded) as { activeIdentityId?: unknown; identities?: Identity[] } | null;
  if (!Array.isArray(config?.identities) || typeof config.activeIdentityId !== 'string') {
    throw new Error('Invalid Web runtime identity catalog');
  }
  const seen = new Set<string>();
  const identities = config.identities.map(identity => {
    if (typeof identity?.id !== 'string' || !identityPattern.test(identity.id) ||
        typeof identity.name !== 'string' || seen.has(identity.id)) {
      throw new Error('Invalid Web runtime identity catalog entry');
    }
    seen.add(identity.id);
    return { id: identity.id, name: identity.name };
  });
  if (!seen.has(config.activeIdentityId)) throw new Error('Invalid active Web runtime identity');
  return { identities, activeIdentityId: config.activeIdentityId };
}

/** Prepares the next browser startup selection while the worker owns the maintenance lease. */
async function manageIdentity(request: Record<string, unknown>): Promise<Record<string, unknown>> {
  if (publication !== null || journalStarted) throw new Error('Finish the interrupted import before changing identities');
  const previous = startupLocal[bootstrapKey];
  const catalog = identityCatalog();
  if (catalog.activeIdentityId === null) throw new Error('Missing Web identity registry');
  const config = JSON.parse(previous);
  if (request.operation === 'createIdentity') {
    const item = request.identity as Identity & { createdAt: number };
    if (typeof item?.id !== 'string' || !identityPattern.test(item.id) || typeof item.name !== 'string' ||
        item.name.trim().length > 80 || !Number.isSafeInteger(item.createdAt) || item.createdAt <= 0 ||
        catalog.identities.some(entry => entry.id === item.id) || await identityDirectory(item.id, false) !== null) {
      throw new Error('Invalid or existing Web identity');
    }
    config.identities.push({ id: item.id, name: item.name, createdAt: item.createdAt });
    config.activeIdentityId = item.id;
  } else {
    const id = selectedIdentity(request.identityId);
    if (request.operation === 'deleteIdentity') {
      if (id === catalog.activeIdentityId) throw new Error('Switch identities before removing the startup identity');
      config.identities = config.identities.filter((entry: Identity) => entry.id !== id);
      delete config.chatBackupDirectories?.[id];
      delete config.chatBackupRetentionCounts?.[id];
    } else {
      config.activeIdentityId = id;
    }
  }
  config.updatedAt = Math.max(Date.now(), config.updatedAt + 1);
  return { previous, next: JSON.stringify(config), identities: config.identities, activeIdentityId: config.activeIdentityId };
}

/** Requires the caller's explicit selection before addressing storage. */
function selectedIdentity(id: unknown): string {
  if (typeof id !== 'string' || !identityPattern.test(id)) {
    throw new Error('Select a Web runtime identity. Global data rescue and import are unsupported.');
  }
  if (!identityCatalog().identities.some(identity => identity.id === id)) throw new Error('Unknown Web runtime identity');
  return id;
}

/** Addresses only the selected identity's packed OPFS directory. */
async function identityDirectory(id: string, create: boolean): Promise<Directory | null> {
  return optionalEntry(async () => {
    const runtime = await root.getDirectoryHandle('runtime', { create });
    const identities = await runtime.getDirectoryHandle('identities', { create });
    return identities.getDirectoryHandle(id, { create });
  });
}

/** Opens the selected identity's logical runtime index and completes any committed compaction. */
async function packedStorage(directory: Directory | null): Promise<PackedStorage | null> {
  if (directory === null) return null;
  const marker = await optionalEntry(() => directory.getFileHandle('operit_runtime_storage.compact.ready'));
  if (marker !== null && (await marker.getFile()).size !== 0) await recoverRuntimeStorageCompaction(directory);
  const [indexFile, dataFile] = await Promise.all([
    optionalEntry(() => directory.getFileHandle(indexName)),
    optionalEntry(() => directory.getFileHandle(dataName)),
  ]);
  if (indexFile === null && dataFile === null) return null;
  if (indexFile === null || dataFile === null) throw new Error('Incomplete runtime OPFS storage');
  const [index, data] = await Promise.all([indexFile.getFile(), dataFile.getFile()]);
  return { indexFile, dataFile, index: await readStorageIndex(index, data.size), dataSize: data.size };
}

/** Calls the shared standalone Rust rescue entry. */
function codec<T>(operation: string, fields: Record<string, unknown> = {}): T {
  const response = JSON.parse(wasm.operitDataRescue(JSON.stringify({ operation, ...fields }))) as { ok: boolean; value: T; error?: string };
  if (response.ok !== true) throw new Error(response.error);
  return response.value;
}

/** Lists logical paths under the scope used by the app snapshot manager. */
function runtimePaths(index: RuntimeIndex): string[] {
  return index.records.filter(([key]) => key.startsWith(`${runtimeStoragePrefix}runtime/`))
    .map(([key]) => key.slice(runtimeStoragePrefix.length));
}

/** Gets the app and shared exclusions for the runtime paths in one index. */
function excludedPaths(index: RuntimeIndex): Set<string> {
  return new Set(codec<string[]>('snapshotExclusions', { paths: runtimePaths(index) }));
}

/** Reads registered opaque secrets from the selected browser namespace. */
function captureSecrets(id: string): Record<string, string> {
  const secrets: Record<string, string> = {};
  for (const key of contract.secretKeys) {
    const value = startupLocal[`operit2.identities.${id}.secrets.${key}`];
    if (value !== undefined) secrets[key] = value;
  }
  codec('validateSnapshotSecrets', { secrets });
  return secrets;
}

/** Exposes logical extents without materializing the packed runtime files. */
async function createSnapshot(id: string): Promise<void> {
  const storage = await packedStorage(await identityDirectory(id, false));
  if (storage !== null) {
    const excluded = excludedPaths(storage.index);
    snapshotData = await storage.dataFile.createSyncAccessHandle();
    const source = { file: storage.dataFile, handle: snapshotData };
    for (const [key, extent] of storage.index.records) {
      if (!key.startsWith(`${runtimeStoragePrefix}runtime/`)) continue;
      const path = key.slice(runtimeStoragePrefix.length);
      if (!excluded.has(path)) sources.set(path, { source, extent });
    }
  }
  const bytes = encoder.encode(JSON.stringify(captureSecrets(id)));
  if (bytes.length > metadataLimit) throw new Error('Host secret payload exceeds 16 MiB');
  snapshotName = `snapshot-${crypto.randomUUID()}`;
  const file = await maintenance.getFileHandle(snapshotName, { create: true });
  snapshotSecrets = await file.createSyncAccessHandle();
  write(snapshotSecrets, 0, bytes);
  sources.set(contract.secretPath, { source: { file, handle: snapshotSecrets }, extent: { offset: 0, byteLength: bytes.length } });
}

/** Releases the packed data handle and deletes the private secret payload. */
async function releaseSnapshot(): Promise<void> {
  sources.clear();
  snapshotData?.close();
  snapshotSecrets?.close();
  snapshotData = null;
  snapshotSecrets = null;
  if (snapshotName !== null) {
    await maintenance.removeEntry(snapshotName);
    snapshotName = null;
  }
}

/** Reads a bounded range from a logical file or a verified staged payload. */
function readPayload(path: string, offset: number, length: number): Uint8Array {
  if (readingStaged) return read(requireStaged(path), offset, length);
  const file = sources.get(path);
  if (file === undefined) throw new Error(`Unknown browser resource: ${path}`);
  const { extent, source } = file;
  return read(source, extent.offset + offset, Math.min(length, Math.max(0, extent.byteLength - offset)));
}

/** Encodes one JSON response at the Rust Host boundary. */
function result(value: unknown = null): string { return JSON.stringify(value); }

/** Returns the storage layout and the identity bound to an interrupted import. */
function description(): Record<string, unknown> {
  return { layout: contract.layout, commitPending: publication !== null, pendingIdentityId: publication?.identityId ?? null };
}

/** Reports raw damaged bootstrap bytes without application parsing. */
function startup(): string {
  const bootstrap = startupLocal[bootstrapKey];
  let encoded: string | null = null;
  if (bootstrap !== undefined) { let binary = ''; for (const byte of encoder.encode(bootstrap)) binary += String.fromCharCode(byte); encoded = btoa(binary); }
  return result({ ...description(), defaultRoots: { runtimeRoot: 'browser-storage/runtime', workspaceRoot: 'browser-storage/workspaces' }, rootsEditable: false, bootstrapBase64: encoded });
}

/** Requires a preallocated staged file. */
function requireStaged(path: string): Source {
  const file = staged.get(path);
  if (file === undefined) throw new Error(`Unprepared import resource: ${path}`);
  return file;
}

/** Assigns a preopened file to the shared engine's archive identifier. */
function assignArchive(id: string, expected: number | null): void {
  if (nextArchive === null || archives.has(id)) throw new Error('Archive resource was not prepared');
  nextArchive.expected = expected; archives.set(id, nextArchive); nextArchive = null;
}

/** Requires a current-session archive identifier. */
function requireArchive(id: string): Archive { const file = archives.get(id); if (file === undefined) throw new Error('Unknown archive identifier'); return file; }

/** Installs only offline storage and archive modules required by the shared engine. */
function installHost(): void {
  scope.__operitHost = {
    dataRescue: {
      startup,
      reportProgress: (encoded: string) => { reportProgress(JSON.parse(encoded) as Progress); return result(); },
      describe: () => result({ ...description(), ...identityCatalog() }),
      listFiles: () => {
        if (publication !== null) throw new Error('Complete the interrupted import before exporting');
        return result([...sources].map(([path, source]) => ({ path, byteLength: source.extent.byteLength, sha256: '' })));
      },
      readFile: readPayload,
      beginRestore: (id: string) => { preparedId = id; return result(); },
      writeRestore: (id: string, path: string, bytes: Uint8Array) => { if (id !== preparedId) throw new Error('Import identifier mismatch'); const source = requireStaged(path); write(source.handle, source.handle.getSize(), bytes); },
      finishRestoreFile: (id: string, path: string) => { if (id !== preparedId) throw new Error('Import identifier mismatch'); requireStaged(path).handle.flush(); return result(); },
      commitRestore: (id: string, manifest: string) => { if (id !== preparedId) throw new Error('Import identifier mismatch'); if (requestIdentity === null) throw new Error('Missing restore identity'); publication = { id, identityId: requestIdentity, manifest: JSON.parse(manifest) as Manifest, baseSize: 0, modifiedAt: Date.now() * 1000 }; return result({ preparedImport: id }); },
      resumeRestore: () => { if (publication === null || publication.identityId !== requestIdentity) throw new Error('No browser import is pending for the selected identity'); return result({ preparedImport: publication.id }); },
      discardRestore: (id: string) => { if (id !== preparedId) throw new Error('Import identifier mismatch'); if (journalStarted) throw new Error('A durable browser import journal must be resumed explicitly'); for (const source of staged.values()) source.handle.close(); staged.clear(); preparedId = null; publication = null; return result(); },
    },
    archiveStaging: {
      createArchive: (id: string, length: number) => assignArchive(id, length),
      createExportArchive: (id: string) => assignArchive(id, null),
      writeExportArchive: (id: string, offset: number, bytes: Uint8Array) => { const file = requireArchive(id); if (file.sealed || bytes.length > 65536) throw new Error('Invalid archive write'); write(file.handle, offset, bytes); },
      archiveFileReference: (id: string) => `data-rescue-export:${id}`,
      appendArchive: (id: string, bytes: Uint8Array) => { const file = requireArchive(id); if (file.sealed || file.expected === null || file.handle.getSize() + bytes.length > file.expected) throw new Error('Invalid upload range'); write(file.handle, file.handle.getSize(), bytes); },
      sealArchive: (id: string) => { const file = requireArchive(id); const size = file.handle.getSize(); if (file.expected !== null && file.expected !== size) throw new Error('Archive length mismatch'); file.handle.flush(); file.sealed = true; return size; },
      readArchive: (id: string, offset: number, length: number) => read(requireArchive(id), offset, length),
      removeArchive: (id: string) => { const file = requireArchive(id); if (file.closed !== true) file.handle.close(); if (file.reference !== undefined) URL.revokeObjectURL(file.reference); archives.delete(id); removedArchives.push(file.name); },
    },
  };
}

/** Validates archive addresses before allocating staging or rewriting an index. */
function validateManifest(manifest: Manifest): void {
  const paths = new Set<string>();
  for (const { path } of manifest.files) {
    segments(path);
    if (path !== contract.secretPath && !path.startsWith('runtime/')) {
      throw new Error('Global or foreign storage archives cannot be imported into a Web identity');
    }
    if (paths.has(path)) throw new Error(`Duplicate runtime snapshot path: ${path}`);
    paths.add(path);
  }
  if (!paths.has(contract.secretPath)) throw new Error('Snapshot is missing its Host secret payload');
}

/** Acquires exclusive access and loads only the standalone rescue export. */
async function initialize(): Promise<void> {
  await new Promise<void>((resolve, reject) => {
    void navigator.locks.request('operit2.data.access', { mode: 'exclusive' }, async lock => {
      if (lock === null) throw new Error('Exclusive maintenance access was not granted');
      resolve();
      await new Promise<void>(() => {});
    }).catch(reject);
  });
  root = await navigator.storage.getDirectory() as unknown as Directory;
  maintenance = await root.getDirectoryHandle('data-rescue', { create: true });
  installHost();
  const dynamicImport = new Function('path', 'return import(path)') as (path: string) => Promise<unknown>;
  wasm = await dynamicImport('./operit_flutter_bridge_worker.js') as WasmModule;
  await wasm.default({ module_or_path: new URL('./operit_flutter_bridge_bg.wasm', import.meta.url) });
  contract = codec<SnapshotContract>('snapshotContract');
  publication = await loadJournal();
}

/** Reads the immutable target and rejects legacy origin-wide publication journals. */
async function loadJournal(): Promise<Journal | null> {
  if (await optionalEntry(() => maintenance.getFileHandle('commit.json')) === null) return null;
  const file = await maintenance.getFileHandle('prepared-journal.json');
  const journal = JSON.parse(await (await file.getFile()).text()) as Journal;
  if (typeof journal?.identityId !== 'string' || !identityPattern.test(journal.identityId) ||
      journal.manifest?.layout !== contract.layout) {
    throw new Error('Interrupted global Web import cannot be resumed as an identity import');
  }
  if (!Number.isSafeInteger(journal.baseSize) || journal.baseSize < 0 ||
      !Number.isSafeInteger(journal.modifiedAt) || journal.modifiedAt < 0) {
    throw new Error('Invalid Web identity import journal');
  }
  validateManifest(journal.manifest);
  journalStarted = true;
  return journal;
}

/** Makes the identity and deterministic append offsets durable before any live write. */
async function saveJournal(journal: Journal): Promise<void> {
  const journalFile = await maintenance.getFileHandle('prepared-journal.json', { create: true });
  await replaceFile(journalFile, encoder.encode(JSON.stringify(journal)));
  const markerFile = await maintenance.getFileHandle('commit.json', { create: true });
  journalStarted = true;
  const marker = await markerFile.createSyncAccessHandle();
  try { marker.flush(); } finally { marker.close(); }
}

/** Preallocates verified logical paths in an isolated staging directory. */
async function prepareImport(manifest: Manifest): Promise<void> {
  validateManifest(manifest);
  await clearStaging();
  const directory = await maintenance.getDirectoryHandle(preparedName, { create: true });
  const progress: Progress = { phase: 'prepareRestore', completed: 0, total: manifest.files.length, unit: 'files' };
  reportProgress(progress);
  for (const { path } of manifest.files) {
    const file = await resource(directory, path, true);
    staged.set(path, { file, handle: await file.createSyncAccessHandle() });
    advance(progress, 1);
  }
}

/** Removes only identity-specific staging owned by this worker. */
async function clearStaging(): Promise<void> {
  for (const source of staged.values()) source.handle.close();
  staged.clear();
  preparedId = null;
  if (await optionalEntry(() => maintenance.getDirectoryHandle(preparedName)) !== null) {
    await maintenance.removeEntry(preparedName, { recursive: true });
  }
}

/** Revalidates every staged payload before replaying a durable journal. */
async function openPendingStaging(journal: Journal): Promise<void> {
  const directory = await maintenance.getDirectoryHandle(preparedName);
  for (const source of staged.values()) source.handle.close();
  staged.clear();
  for (const { path } of journal.manifest.files) {
    const file = await resource(directory, path, false);
    staged.set(path, { file, handle: await file.createSyncAccessHandle() });
  }
  readingStaged = true;
  try { codec('verifyFiles', { manifest: journal.manifest }); }
  finally { readingStaged = false; }
}

/** Validates the registered secret set before touching the live destination. */
function readSecrets(): Record<string, string> {
  const source = requireStaged(contract.secretPath);
  const size = source.handle.getSize();
  if (size > metadataLimit) throw new Error('Host secret payload exceeds 16 MiB');
  const bytes = new Uint8Array(size);
  if (source.handle.read(bytes, { at: 0 }) !== size) throw new Error('Truncated Host secret payload');
  const secrets = JSON.parse(decoder.decode(bytes)) as Record<string, string>;
  codec('validateSnapshotSecrets', { secrets });
  return secrets;
}

/** Builds a replacement index while retaining all non-snapshot records and their original extents. */
function publicationIndex(journal: Journal, index: RuntimeIndex): { bytes: Uint8Array<ArrayBuffer>; end: number } {
  const paths = new Set(runtimePaths(index));
  const excluded = excludedPaths(index);
  const records = new Map<string, RuntimeExtent>();
  for (const [key, extent] of index.records) {
    const path = key.slice(runtimeStoragePrefix.length);
    if (key.startsWith(runtimeStoragePrefix) && paths.has(path) && !excluded.has(path)) continue;
    if (extent.offset + extent.byteLength > journal.baseSize) throw new Error(`Retained OPFS extent overlaps the import: ${key}`);
    records.set(key, extent);
  }
  let end = journal.baseSize;
  const imported = journal.manifest.files.filter(file => file.path !== contract.secretPath);
  const forbidden = codec<string[]>('snapshotExclusions', { paths: imported.map(file => file.path) });
  if (forbidden.length !== 0) throw new Error('Identity import journal addresses protected runtime paths');
  for (const { path, byteLength } of imported) {
    records.set(`${runtimeStoragePrefix}${path}`, { offset: end, byteLength, modifiedAt: journal.modifiedAt });
    end += byteLength;
    if (!Number.isSafeInteger(end)) throw new Error('Runtime OPFS extent overflow');
  }
  for (const key of records.keys()) {
    if (!key.startsWith(`${runtimeStoragePrefix}runtime/`)) continue;
    for (let slash = key.indexOf('/'); slash !== -1; slash = key.indexOf('/', slash + 1)) {
      if (records.has(key.slice(0, slash))) throw new Error(`Runtime file conflicts with an ancestor: ${key}`);
    }
  }
  const bytes = encoder.encode(JSON.stringify({ version: 2, records: [...records] }));
  if (bytes.length > metadataLimit) throw new Error('Updated runtime OPFS index exceeds 16 MiB');
  return { bytes, end };
}

/** Atomically replaces a file after its full content has been written. */
async function replaceFile(file: FileHandle, bytes: Uint8Array<ArrayBuffer>): Promise<void> {
  const output = await file.createWritable();
  try { await output.write(bytes); }
  catch (error) { await output.abort(); throw error; }
  await output.close();
}

/** Publishes only to the pinned identity, with repeatable writes after interruption. */
async function publish(journal: Journal): Promise<Record<string, unknown>> {
  const secrets = readSecrets();
  const existing = await identityDirectory(journal.identityId, false);
  if (journalStarted && journal.baseSize === 0 && existing !== null) {
    // A first import can be interrupted between creation of the two empty containers.
    await existing.getFileHandle(indexName, { create: true });
    await existing.getFileHandle(dataName, { create: true });
  }
  const storage = await packedStorage(existing);
  if (!journalStarted) journal.baseSize = storage?.dataSize ?? 0;
  const currentSize = storage?.dataSize ?? 0;
  const plan = publicationIndex(journal, storage?.index ?? { version: 2, records: [] });
  if (currentSize < journal.baseSize || currentSize > plan.end) throw new Error('Identity storage changed since import was prepared');
  if (!journalStarted) await saveJournal(journal);
  const directory = await identityDirectory(journal.identityId, true);
  if (directory === null) throw new Error('Cannot open the selected identity storage');
  const indexFile = await directory.getFileHandle(indexName, { create: true });
  const output = await (await directory.getFileHandle(dataName, { create: true })).createSyncAccessHandle();
  const progress: Progress = { phase: 'publish', completed: 0, total: plan.end - journal.baseSize, unit: 'bytes' };
  reportProgress(progress);
  try {
    let offset = journal.baseSize;
    for (const file of journal.manifest.files) {
      if (file.path === contract.secretPath) continue;
      const source = requireStaged(file.path);
      for (let position = 0; position < file.byteLength; position += 65536) {
        const length = Math.min(65536, file.byteLength - position);
        copyStorageRange(source.handle, output, position, offset, length);
        offset += length;
        advance(progress, length);
      }
    }
    output.flush();
  } finally { output.close(); }
  await replaceFile(indexFile, plan.bytes);
  publicationReady = true;
  return { requiresLocalStorageCommit: true, identityId: journal.identityId,
    secretChanges: contract.secretKeys.map(key => [key, secrets[key] ?? null]) };
}

const packageRecordPath = /^runtime\/extensions\/(device|space)\/records\/package-[0-9a-f]{64}\.json$/;

/** Rejects ambiguous keys or invalid extents before using the runtime index. */
async function readStorageIndex(index: File, dataSize: number): Promise<RuntimeIndex> {
  if (index.size === 0) return { version: 2, records: [] };
  if (index.size > metadataLimit) throw new Error('Runtime OPFS index exceeds 16 MiB');
  const parsed = JSON.parse(decoder.decode(await index.arrayBuffer())) as RuntimeIndex | null;
  if (!Array.isArray(parsed?.records) || (parsed.version !== undefined && parsed.version !== 2)) {
    throw new Error('Invalid runtime OPFS index');
  }
  const keys = new Set<string>();
  const modifiedAt = index.lastModified * 1000;
  for (const entry of parsed.records) {
    if (!Array.isArray(entry) || entry.length !== 2 || typeof entry[0] !== 'string' || keys.has(entry[0])) {
      throw new Error('Invalid runtime OPFS index key');
    }
    const [key, extent] = entry;
    if (!extent || !Number.isSafeInteger(extent.offset) || !Number.isSafeInteger(extent.byteLength) ||
        extent.offset < 0 || extent.byteLength < 0 || extent.offset + extent.byteLength > dataSize ||
        (parsed.version === 2 && (!Number.isSafeInteger(extent.modifiedAt) || extent.modifiedAt! < 0))) {
      throw new Error(`Invalid runtime OPFS extent: ${key}`);
    }
    if (parsed.version === undefined) extent.modifiedAt = modifiedAt;
    keys.add(key);
  }
  return { version: 2, records: parsed.records };
}

/** Passes only package descriptors to the shared offline processor. */
function processRescuePlugins(request: Record<string, unknown>, records: Record<string, number[]>): {
  result: unknown; update: [string, number[]] | null;
} {
  const encoded = { operation: request.operation, identityId: request.identityId, id: request.id, enabled: request.enabled, records };
  const response = JSON.parse(wasm.operitDataRescue(JSON.stringify(encoded)));
  if (response.ok !== true) throw new Error(response.error);
  return response.value;
}

/** Flushes an appended extent before atomically replacing its index entry. */
async function publishPluginRecord(indexFile: FileHandle, dataFile: FileHandle, index: RuntimeIndex,
    dataSize: number, entry: [string, RuntimeExtent], bytes: Uint8Array): Promise<void> {
  if (!Number.isSafeInteger(dataSize + bytes.length)) throw new Error('Runtime OPFS extent overflow');
  entry[1] = { ...entry[1], offset: dataSize, byteLength: bytes.length,
    modifiedAt: Math.max(Date.now() * 1000, entry[1].modifiedAt! + 1) };
  const indexBytes = encoder.encode(JSON.stringify(index));
  if (indexBytes.length > metadataLimit) throw new Error('Updated runtime OPFS index exceeds 16 MiB');
  const output = await indexFile.createWritable();
  try {
    const data = await dataFile.createSyncAccessHandle();
    try {
      if (data.getSize() !== dataSize) throw new Error('Runtime OPFS data changed during maintenance');
      write(data, dataSize, bytes);
      data.flush();
    } finally { data.close(); }
    await output.write(indexBytes);
  } catch (error) {
    await output.abort();
    throw error;
  }
  await output.close();
}

/** Reads and updates package descriptors only in the explicitly selected identity. */
async function rescuePlugins(request: Record<string, unknown>, id: string): Promise<unknown> {
  const storage = await packedStorage(await identityDirectory(id, false));
  if (storage === null) return processRescuePlugins(request, {}).result;
  const { index, indexFile, dataFile, dataSize } = storage;
  const data = await dataFile.getFile();
  const records: Record<string, number[]> = {};
  const descriptors = new Map<string, [string, RuntimeExtent]>();
  for (const entry of index.records) {
    const [key, { offset, byteLength }] = entry;
    if (!key.startsWith(runtimeStoragePrefix)) continue;
    const path = key.slice(runtimeStoragePrefix.length);
    if (!packageRecordPath.test(path)) continue;
    if (byteLength > metadataLimit) throw new Error(`Oversized plugin record: ${path}`);
    const bytes = new Uint8Array(await data.slice(offset, offset + byteLength).arrayBuffer());
    if (bytes.length !== byteLength) throw new Error(`Truncated plugin record: ${path}`);
    records[path] = Array.from(bytes);
    descriptors.set(path, entry);
  }
  const { result, update } = processRescuePlugins(request, records);
  if (update !== null) {
    const [path, bytes] = update;
    const entry = descriptors.get(path);
    if (entry === undefined) throw new Error('Plugin update does not address an existing descriptor');
    await publishPluginRecord(indexFile, dataFile, index, dataSize, entry, Uint8Array.from(bytes));
  }
  return result;
}

/** Opens one privately staged archive bound to the selected identity. */
async function prepareArchive(identityId: string): Promise<void> {
  const directory = await maintenance.getDirectoryHandle('archives', { create: true });
  const name = crypto.randomUUID();
  const file = await directory.getFileHandle(name, { create: true });
  nextArchive = { file, handle: await file.createSyncAccessHandle(), name, expected: null, sealed: false, identityId };
}

/** Verifies that an archive belongs to the identity carried by the current request. */
function selectedArchive(archiveId: unknown, identityId: string): Archive {
  if (typeof archiveId !== 'string') throw new Error('Missing archive identifier');
  const archive = requireArchive(archiveId);
  if (archive.identityId !== identityId) throw new Error('Archive belongs to a different Web runtime identity');
  return archive;
}

/** Reports a layout mismatch as an explicit refusal to import foreign storage. */
function inspectArchive(request: Record<string, unknown>): Manifest {
  try { return codec<Manifest>('inspect', request); }
  catch (error) {
    if (error instanceof Error && error.message === 'This archive uses a different Host storage layout') {
      throw new Error('Global Web data rescue archives cannot be imported by identity. Select an operit.runtime.v1 snapshot.');
    }
    throw error;
  }
}

/** Completes one request without loading application or plugin services. */
async function execute(request: Record<string, unknown>, local: Record<string, string>): Promise<unknown> {
  startupLocal = local;
  if (ready === null) ready = initialize();
  await ready;
  const operation = request.operation as string;
  if (operation === 'open') return codec('open');
  if (operation === 'configureAutomatic' || operation === 'configure') return codec(operation, request);
  if (operation === 'createIdentity' || operation === 'switchIdentity' || operation === 'deleteIdentity') return manageIdentity(request);
  if (operation === 'close') {
    for (const id of archives.keys()) codec('discardArchive', { archiveId: id });
    if (!journalStarted) await clearStaging();
    else for (const source of staged.values()) source.handle.close();
    staged.clear();
    return codec('close');
  }
  if (operation === 'describe') {
    if (request.identityId !== undefined) selectedIdentity(request.identityId);
    return codec('describe');
  }
  if (operation === 'resumeRestore') {
    if (!journalStarted || publication === null) throw new Error('No interrupted identity import');
    const identityId = selectedIdentity(request.identityId);
    if (publication.identityId !== identityId) throw new Error('No interrupted import for the selected identity');
    await openPendingStaging(publication);
    return publish(publication);
  }
  const identityId = selectedIdentity(request.identityId);
  if (operation === 'diagnosticLogs') {
    try {
      const storage = await packedStorage(await identityDirectory(identityId, false));
      const record = storage?.index.records.find(([key]) => key === `${runtimeStoragePrefix}runtime/logs/operit.log`);
      if (!record) return { coreError: 'No persisted Core log' };
      const { offset, byteLength } = record[1];
      const file = await storage.dataFile.getFile();
      const skip = Math.max(0, byteLength - 1024 * 1024);
      const tail = await file.slice(offset + skip, offset + byteLength).text();
      return { core: (skip ? '[Earlier log entries omitted]\n' : '') + tail };
    } catch (error) { return { coreError: String(error) }; }
  }
  if (operation === 'finishPublication') {
    if (!publicationReady || publication?.identityId !== identityId) throw new Error('Publication is not ready for this identity');
    await maintenance.removeEntry('commit.json');
    publicationReady = false;
    journalStarted = false;
    publication = null;
    await clearStaging();
    return { restored: true };
  }
  if (publication !== null && operation !== 'discardArchive') {
    throw new Error(`Complete the interrupted import for ${publication.identityId} first`);
  }
  if (operation === 'listRescuePlugins' || operation === 'setRescuePlugin') return rescuePlugins(request, identityId);
  if (operation === 'export') {
    await createSnapshot(identityId);
    await prepareArchive(identityId);
    const value = codec<{ archiveId: string; fileReference: string }>('export', request);
    const archive = selectedArchive(value.archiveId, identityId);
    archive.handle.close();
    archive.closed = true;
    archive.reference = URL.createObjectURL(await archive.file.getFile());
    value.fileReference = archive.reference;
    return value;
  }
  if (operation === 'beginUpload') {
    await prepareArchive(identityId);
    return codec(operation, request);
  }
  if (!['uploadChunk', 'sealUpload', 'discardArchive', 'inspect', 'restore'].includes(operation)) {
    throw new Error('Unknown Web data rescue operation');
  }
  const archive = selectedArchive(request.archiveId, identityId);
  if (operation === 'inspect' || operation === 'restore') {
    if (archive.closed === true) {
      archive.handle = await archive.file.createSyncAccessHandle();
      archive.closed = false;
    }
    const manifest = inspectArchive({ ...request, operation: 'inspect' });
    if (operation === 'inspect') return manifest;
    requestIdentity = identityId;
    await prepareImport(manifest);
    codec('restore', request);
    if (publication === null) throw new Error('Missing prepared identity import');
    return publish(publication);
  }
  return codec(operation, request);
}

/** Serializes offline commands and releases private staging after each request. */
async function runRequest(request: Record<string, unknown>, local: Record<string, string>): Promise<unknown> {
  try { return await execute(request, local); }
  catch (error) {
    if (request.operation === 'restore' && requestIdentity !== null && !journalStarted) {
      publication = null;
      await clearStaging();
    }
    throw error;
  } finally {
    requestIdentity = null;
    if (request.operation === 'export') await releaseSnapshot();
    if (nextArchive !== null) {
      nextArchive.handle.close();
      removedArchives.push(nextArchive.name);
      nextArchive = null;
    }
    if (removedArchives.length > 0) {
      const directory = await maintenance.getDirectoryHandle('archives');
      for (const name of removedArchives.splice(0)) await directory.removeEntry(name);
    }
  }
}

/** Resolves one request at a time under the maintenance worker's origin lease. */
scope.addEventListener('message', (event: MessageEvent<{ id: number; request: Record<string, unknown>; localStorage: Record<string, string> }>) => {
  const message = event.data;
  queue = queue.then(async () => {
    try {
      progressRequest = message.id;
      lastProgressPhase = '';
      const value = await runRequest(message.request, message.localStorage);
      scope.postMessage({ id: message.id, value: { ok: true, value } });
    } catch (error) {
      scope.postMessage({ id: message.id, value: { ok: false, error: String(error) } });
    }
  });
});