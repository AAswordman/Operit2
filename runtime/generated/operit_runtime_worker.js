import { MessagePack } from "./operit_messagepack.js";
import { requireBrowserSharedMemory } from "./browser_system_capabilities.js";
import { RuntimeStorageCompaction, copyStorageRange } from "./runtime_storage_compaction.js";
requireBrowserSharedMemory();
function createRandomUuid() {
    const bytes = new Uint8Array(16);
    globalThis.crypto.getRandomValues(bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    const hex = Array.from(bytes, byte => byte.toString(16).padStart(2, "0"));
    return [
        hex.slice(0, 4).join(""),
        hex.slice(4, 6).join(""),
        hex.slice(6, 8).join(""),
        hex.slice(8, 10).join(""),
        hex.slice(10, 16).join(""),
    ].join("-");
}
const workerGlobal = globalThis;
const controlStateIndex = 0;
const controlLengthIndex = 1;
const terminalFilesystemBuffer = new SharedArrayBuffer(1024 * 1024 + 12);
const terminalFilesystemHeader = new Int32Array(terminalFilesystemBuffer, 0, 3);
const terminalFilesystemPayload = new Uint8Array(terminalFilesystemBuffer, 12);
const controlReady = 1;
const controlPayloadReady = 2;
const runtimeStorageDataFileName = "operit_runtime_storage.data";
const runtimeStorageIndexFileName = "operit_runtime_storage.index";
const archiveStagingDataFileName = "operit_archive_staging.data";
const runtimeStoragePrefix = "operit2.runtime.";
const runtimeIdentityId = requiredRuntimeIdentityId();
const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder();
let runtimeStorage = null;
let archiveStaging = null;
let runtimeStorageInitialization = null;
let releaseRuntimeStorageOwnership = null;
let nextHostCallId = 0;
const mainHostModules = new Map();
const workerInboundMessageRegistrations = new Map();
let activeHostClientId = null;
let runtimeOperationQueue = Promise.resolve();
const runtimeParallelOperations = new Set();
let shutdownRequested = false;
let shutdownPromise = null;
workerGlobal.__OPERIT_RUNTIME_WORKER__ = true;
workerGlobal.__operitRuntimeWorkerEnsureStorage = initializeRuntimeWorkerStorage;
workerGlobal.__operitRuntimeWorkerStorage = runtimeStorageBridge();
workerGlobal.__operitRuntimeWorkerArchiveStaging = archiveStagingBridge();
registerWorkerInboundMessages();
const workerReady = initializeRuntimeWorker();
workerGlobal.addEventListener("message", handleWorkerMessage);
async function initializeRuntimeWorker() {
    await initializeRuntimeWorkerStorage();
    await importWorkerScript("./operit_runtime_bridge.js");
    installWorkerHostProxy();
}
function importWorkerScript(path) {
    const dynamicImport = new Function("path", "return import(path)");
    return dynamicImport(path);
}
function handleWorkerMessage(event) {
    const message = event.data;
    if (typeof message !== "object" || message === null) {
        return;
    }
    if (Reflect.get(message, "type") === "terminalFilesystemWake") {
        serviceTerminalFilesystem();
        return;
    }
    const type = Reflect.get(message, "type");
    if (typeof type !== "string") {
        return;
    }
    const registration = workerInboundMessageRegistrations.get(type);
    if (registration === undefined || !registration.validate(message)) {
        return;
    }
    registration.handle(message);
}
function registerWorkerInboundMessages() {
    registerWorkerInboundMessage("configure", isWorkerConfiguration, configureWorker);
    registerWorkerInboundMessage("shutdown", isWorkerShutdownRequest, requestWorkerShutdown);
    registerWorkerInboundMessage("hostPayload", isWorkerHostPayload, receiveMainHostPayload);
    registerWorkerInboundMessage("coreRequest", isWorkerCoreRequest, enqueueCoreRequest);
}
function registerWorkerInboundMessage(type, validate, handle) {
    if (workerInboundMessageRegistrations.has(type)) {
        throw new Error(`worker inbound message is registered more than once: ${type}`);
    }
    workerInboundMessageRegistrations.set(type, {
        validate,
        handle: (message) => handle(message),
    });
}
function isWorkerConfiguration(value) {
    return typeof value === "object" && value !== null &&
        value.type === "configure" &&
        typeof value.clientId === "string";
}
function configureWorker(message) {
    if (activeHostClientId !== null && activeHostClientId !== message.clientId) {
        throw new Error("runtime worker owner identity cannot change");
    }
    activeHostClientId = message.clientId;
}
function enqueueCoreRequest(message) {
    if (shutdownRequested) {
        postWorkerMessage({
            type: "coreError",
            id: message.id,
            message: "runtime worker is shutting down",
            clientId: message.clientId,
        });
        return;
    }
    const execute = async () => {
        try {
            await workerReady;
            await executeCoreRequest(message);
        }
        catch (error) {
            postWorkerMessage({ type: "coreError", id: message.id, message: errorMessage(error), clientId: message.clientId });
        }
    };
    const registration = workerCoreOperationRegistrations.get(message.operation);
    if (registration?.execution === "parallel") {
        const operation = execute();
        runtimeParallelOperations.add(operation);
        void operation.finally(() => runtimeParallelOperations.delete(operation));
        return;
    }
    runtimeOperationQueue = runtimeOperationQueue.then(execute, execute);
}
function isWorkerShutdownRequest(value) {
    return typeof value === "object" && value !== null && value.type === "shutdown";
}
function requestWorkerShutdown() {
    if (shutdownPromise !== null) {
        return;
    }
    shutdownRequested = true;
    Atomics.store(terminalFilesystemHeader, 0, -1);
    Atomics.notify(terminalFilesystemHeader, 0);
    Atomics.add(terminalFilesystemHeader, 2, 1);
    Atomics.notify(terminalFilesystemHeader, 2);
    shutdownPromise = (async () => {
        try {
            await workerReady;
        }
        catch {
        }
        await runtimeOperationQueue;
        await Promise.all(runtimeParallelOperations);
        archiveStaging?.close();
        runtimeStorage?.close();
        archiveStaging = null;
        runtimeStorage = null;
        releaseRuntimeStorageOwnership?.();
        releaseRuntimeStorageOwnership = null;
        postWorkerMessage({ type: "shutdownComplete" });
    })();
}
function isWorkerCoreRequest(value) {
    if (typeof value !== "object" || value === null) {
        return false;
    }
    const message = value;
    return message.type === "coreRequest" &&
        typeof message.id === "number" &&
        typeof message.operation === "string" &&
        (message.payload instanceof Uint8Array || typeof message.payload === "string");
}
function isWorkerHostPayload(value) {
    if (typeof value !== "object" || value === null) {
        return false;
    }
    const message = value;
    return message.type === "hostPayload" &&
        typeof message.id === "number" &&
        message.payload instanceof SharedArrayBuffer &&
        message.control instanceof SharedArrayBuffer;
}
async function executeCoreRequest(message) {
    const previousClientId = activeHostClientId;
    activeHostClientId = message.clientId ?? null;
    try {
        const runtime = workerGlobal.__operitRuntime;
        if (runtime === undefined) {
            throw new Error("worker runtime bridge is unavailable");
        }
        const result = await invokeRuntimeOperation(runtime, message);
        const response = Uint8Array.from(result);
        postWorkerMessage({ type: "coreResult", id: message.id, response, clientId: message.clientId }, [response.buffer]);
    }
    catch (error) {
        postWorkerMessage({ type: "coreError", id: message.id, message: errorMessage(error), clientId: message.clientId });
    }
    finally {
        activeHostClientId = previousClientId;
    }
}
function invokeRuntimeOperation(runtime, message) {
    const registration = workerCoreOperationRegistrations.get(message.operation);
    if (registration === undefined) {
        throw new Error(`worker Core operation is not registered: ${message.operation}`);
    }
    return registration.invoke(runtime, message);
}
const workerCoreOperationRegistrations = new Map([
    ["call", { execution: "serialized", invoke: (runtime, message) => runtime.call(requireBytesPayload(message)) }],
    ["emitRuntimeEvent", { execution: "serialized", invoke: async (runtime, message) => new TextEncoder().encode(await runtime.emitRuntimeEvent(requireStringPayload(message))) }],
    ["controlCall", { execution: "parallel", invoke: (runtime, message) => runtime.controlCall(requireBytesPayload(message)) }],
    ["pushOpen", { execution: "parallel", invoke: (runtime, message) => runtime.pushOpen(requireBytesPayload(message)) }],
    ["pushItem", { execution: "parallel", invoke: (runtime, message) => runtime.pushItem(requireBytesPayload(message)) }],
    ["pushClose", { execution: "parallel", invoke: (runtime, message) => runtime.pushClose(requireStringPayload(message)) }],
    ["watchSnapshot", { execution: "parallel", invoke: (runtime, message) => runtime.watchSnapshot(requireBytesPayload(message)) }],
    ["watchStream", { execution: "parallel", invoke: (runtime, message) => runtime.watchStream(requireBytesPayload(message), event => {
                const copiedEvent = Uint8Array.from(event);
                if (event.length < 9)
                    throw new Error("Truncated Core watch frame");
                postWorkerMessage({ type: "coreWatchEvent", id: message.id, event: copiedEvent, clientId: message.clientId }, [copiedEvent.buffer]);
            }) }],
    ["closeWatchStream", { execution: "parallel", invoke: (runtime, message) => runtime.closeWatchStream(requireStringPayload(message)) }],
]);
function requireBytesPayload(message) {
    if (!(message.payload instanceof Uint8Array)) {
        throw new Error(`worker Core operation ${message.operation} requires binary payload`);
    }
    return message.payload;
}
function requireStringPayload(message) {
    if (typeof message.payload !== "string") {
        throw new Error(`worker Core operation ${message.operation} requires string payload`);
    }
    return message.payload;
}
function installWorkerHostProxy() {
    const localHost = workerGlobal.__operitHost;
    if (localHost === undefined) {
        throw new Error("worker runtime did not install a local host bridge");
    }
    const workerHostModules = workerGlobal.__operitWorkerHostModules;
    if (workerHostModules === undefined) {
        throw new Error("worker runtime did not install its host module registry");
    }
    const mainHostModuleRegistry = workerGlobal.__operitMainHostModules;
    if (mainHostModuleRegistry === undefined) {
        throw new Error("worker runtime did not install its main host module registry");
    }
    const localModules = localHost;
    workerGlobal.__operitHost = new Proxy(localModules, {
        get(target, property) {
            if (typeof property !== "string") {
                return Reflect.get(target, property);
            }
            const module = Reflect.get(target, property);
            if (module === undefined) {
                throw new Error(`worker host module is not registered: ${property}`);
            }
            if (workerHostModules.has(module)) {
                return module;
            }
            if (mainHostModuleRegistry.has(module)) {
                if (property === "ice") {
                    if (activeHostClientId === null)
                        throw new Error("ICE Host has no owning page");
                    return mainHostModule(property, activeHostClientId);
                }
                return mainHostModule(property);
            }
            throw new Error(`worker host module has no execution owner: ${property}`);
        },
    });
}
function mainHostModule(module, owner) {
    const key = owner === undefined ? module : JSON.stringify([module, owner]);
    const cached = mainHostModules.get(key);
    if (cached !== undefined) {
        return cached;
    }
    const proxy = new Proxy({}, {
        get(_target, property) {
            if (typeof property !== "string") {
                return undefined;
            }
            return (...args) => callMainHost(module, property, args, owner);
        },
    });
    mainHostModules.set(key, proxy);
    return proxy;
}
function serviceTerminalFilesystem() {
    if (Atomics.compareExchange(terminalFilesystemHeader, 0, 1, 3) !== 1)
        return;
    let encoded;
    try {
        const length = Atomics.load(terminalFilesystemHeader, 1);
        if (length <= 0 || length > terminalFilesystemPayload.length)
            throw new Error("Invalid terminal filesystem request");
        const request = MessagePack.decode(terminalFilesystemPayload.slice(0, length));
        if (!Array.isArray(request) || typeof request[0] !== "string" || !Array.isArray(request[1])) {
            throw new Error("Invalid terminal filesystem operation");
        }
        const host = workerGlobal.__operitHost;
        const module = host.terminalFilesystem;
        const method = module?.[request[0]];
        if (typeof method !== "function" || !Object.hasOwn(module, request[0]))
            throw new Error("Unknown terminal filesystem operation");
        encoded = MessagePack.encode([0, method.apply(module, request[1])]);
        if (encoded.length > terminalFilesystemPayload.length)
            throw new Error("Terminal filesystem response exceeds channel capacity");
    }
    catch (error) {
        encoded = MessagePack.encode([1, errorMessage(error)]);
    }
    terminalFilesystemPayload.set(encoded);
    Atomics.store(terminalFilesystemHeader, 1, encoded.length);
    Atomics.compareExchange(terminalFilesystemHeader, 0, 3, 2);
    Atomics.notify(terminalFilesystemHeader, 0);
}
function waitForMainHost(control) {
    while (Atomics.load(control, controlStateIndex) === 0) {
        const generation = Atomics.load(terminalFilesystemHeader, 2);
        if (Atomics.load(terminalFilesystemHeader, 0) === -1)
            throw new Error("Runtime worker owner stopped");
        serviceTerminalFilesystem();
        if (Atomics.load(control, controlStateIndex) === 0)
            Atomics.wait(terminalFilesystemHeader, 2, generation);
    }
}
function callMainHost(module, method, args, owner) {
    const hostClientId = owner ?? activeHostClientId;
    if (hostClientId === null) {
        throw new Error("runtime worker host call has no client identity");
    }
    const id = ++nextHostCallId;
    const controlBuffer = new SharedArrayBuffer(Int32Array.BYTES_PER_ELEMENT * 2);
    const control = new Int32Array(controlBuffer);
    postWorkerMessage({
        type: "hostCall",
        id,
        module,
        method,
        args,
        filesystem: terminalFilesystemBuffer,
        control: controlBuffer,
        clientId: hostClientId,
    });
    waitForMainHost(control);
    if (Atomics.load(control, controlStateIndex) !== controlReady) {
        throw new Error("main-thread host did not provide response metadata");
    }
    const payloadLength = Atomics.load(control, controlLengthIndex);
    if (payloadLength <= 0) {
        throw new Error("main-thread host returned an invalid response length");
    }
    const payloadBuffer = new SharedArrayBuffer(payloadLength);
    Atomics.store(control, controlStateIndex, 0);
    postWorkerMessage({
        type: "hostPayload",
        id,
        payload: payloadBuffer,
        control: controlBuffer,
        clientId: hostClientId,
    });
    waitForMainHost(control);
    if (Atomics.load(control, controlStateIndex) !== controlPayloadReady) {
        throw new Error("main-thread host did not provide response payload");
    }
    const encoded = Uint8Array.from(new Uint8Array(payloadBuffer));
    const envelope = MessagePack.decode(encoded);
    if (!Array.isArray(envelope) || envelope.length !== 2 || typeof envelope[0] !== "number") {
        throw new Error("main-thread host response is invalid");
    }
    if (envelope[0] !== 0) {
        throw new Error(String(envelope[1]));
    }
    return envelope[1];
}
function receiveMainHostPayload(message) {
    const control = new Int32Array(message.control);
    Atomics.store(control, controlStateIndex, controlPayloadReady);
    Atomics.notify(control, controlStateIndex);
    Atomics.add(terminalFilesystemHeader, 2, 1);
    Atomics.notify(terminalFilesystemHeader, 2);
}
async function initializeRuntimeWorkerStorage() {
    if (runtimeStorage !== null && archiveStaging !== null) {
        return;
    }
    const activeInitialization = runtimeStorageInitialization;
    if (activeInitialization !== null) {
        return activeInitialization;
    }
    const initialization = initializeRuntimeWorkerStorageOnce();
    runtimeStorageInitialization = initialization;
    try {
        await initialization;
    }
    finally {
        if (runtimeStorageInitialization === initialization) {
            runtimeStorageInitialization = null;
        }
    }
}
async function initializeRuntimeWorkerStorageOnce() {
    await new Promise((resolve, reject) => {
        void navigator.locks.request("operit2.data.access", { mode: "shared" }, async () => {
            await navigator.locks.request(`operit2.identities.${runtimeIdentityId}.runtime.storage`, { mode: "exclusive" }, async () => {
                await openRuntimeWorkerStores();
                const lifetime = new Promise(release => { releaseRuntimeStorageOwnership = release; });
                resolve();
                await lifetime;
            });
        }).catch(reject);
    });
}
async function openRuntimeWorkerStores() {
    const root = await runtimeOpfsRoot();
    const storage = await RuntimeWorkerStorage.open(root);
    let staging = null;
    try {
        staging = await RuntimeWorkerArchiveStaging.open(root);
        runtimeStorage = storage;
        archiveStaging = staging;
    }
    catch (error) {
        staging?.close();
        storage.close();
        throw error;
    }
}
async function runtimeOpfsRoot() {
    const storage = navigator.storage;
    if (storage === undefined || typeof storage.getDirectory !== "function") {
        throw new Error("OPFS is unavailable for the Web runtime worker");
    }
    const root = (await storage.getDirectory());
    const runtimeRoot = await root.getDirectoryHandle("runtime", { create: true });
    const identitiesRoot = await runtimeRoot.getDirectoryHandle("identities", { create: true });
    return identitiesRoot.getDirectoryHandle(runtimeIdentityId, { create: true });
}
function requiredRuntimeIdentityId() {
    const identityId = new URL(workerGlobal.location.href).searchParams.get("identity");
    if (identityId === null || !/^identity-[a-z0-9-]+$/.test(identityId)) {
        throw new Error("Runtime worker identity is missing or invalid");
    }
    return identityId;
}
function requiredRuntimeStorage() {
    if (runtimeStorage === null) {
        throw new Error("runtime OPFS storage is not initialized");
    }
    return runtimeStorage;
}
function requiredArchiveStaging() {
    if (archiveStaging === null) {
        throw new Error("archive OPFS staging is not initialized");
    }
    return archiveStaging;
}
function runtimeStorageBridge() {
    return {
        modifiedAt(prefix, path) {
            return requiredRuntimeStorage().modifiedAt(storageKey(prefix, path));
        },
        setModifiedAt(prefix, path, modifiedAt) {
            requiredRuntimeStorage().setModifiedAt(storageKey(prefix, path), modifiedAt);
        },
        read(prefix, path) {
            return requiredRuntimeStorage().read(storageKey(prefix, path));
        },
        readRange(prefix, path, offset, length) {
            return requiredRuntimeStorage().readRange(storageKey(prefix, path), offset, length);
        },
        fileSize(prefix, path) {
            return requiredRuntimeStorage().fileSize(storageKey(prefix, path));
        },
        move(fromPrefix, from, toPrefix, to) {
            requiredRuntimeStorage().move(storageKey(fromPrefix, from), storageKey(toPrefix, to));
        },
        write(prefix, path, content) {
            requiredRuntimeStorage().write(storageKey(prefix, path), content);
        },
        append(prefix, path, content) {
            requiredRuntimeStorage().append(storageKey(prefix, path), content);
        },
        flush(prefix, path) {
            requiredRuntimeStorage().flush(storageKey(prefix, path));
        },
        hasFile(prefix, path) {
            return requiredRuntimeStorage().hasFile(storageKey(prefix, path));
        },
        exists(prefix, path) {
            return requiredRuntimeStorage().exists(storageKey(prefix, path));
        },
        delete(prefix, path, recursive) {
            requiredRuntimeStorage().delete(storageKey(prefix, path), recursive);
        },
        list(prefix, path) {
            return requiredRuntimeStorage().list(prefix, path);
        },
        createWriteSession(path) {
            return requiredRuntimeStorage().createWriteSession(storageKey(runtimeStoragePrefix, path));
        },
        writeSessionChunk(sessionId, content) {
            requiredRuntimeStorage().writeSessionChunk(sessionId, content);
        },
        commitWriteSession(sessionId) {
            requiredRuntimeStorage().commitWriteSession(sessionId);
        },
        discardWriteSession(sessionId) {
            requiredRuntimeStorage().discardWriteSession(sessionId);
        },
    };
}
function archiveStagingBridge() {
    return {
        createArchive(archiveId, expectedByteLength) {
            requiredArchiveStaging().create(archiveId, expectedByteLength);
        },
        createExportArchive(archiveId) {
            requiredArchiveStaging().createExport(archiveId);
        },
        writeExportArchive(archiveId, offset, content) {
            requiredArchiveStaging().writeExport(archiveId, offset, content);
        },
        archiveFileReference(archiveId) {
            return requiredArchiveStaging().fileReference(archiveId);
        },
        appendArchive(archiveId, content) {
            requiredArchiveStaging().append(archiveId, content);
        },
        sealArchive(archiveId) {
            return requiredArchiveStaging().seal(archiveId);
        },
        readArchive(archiveId, offset, length) {
            return requiredArchiveStaging().read(archiveId, offset, length);
        },
        removeArchive(archiveId) {
            requiredArchiveStaging().remove(archiveId);
        },
    };
}
function storageKey(prefix, path) {
    const normalized = path.replaceAll("\\", "/").replace(/^\/+/, "");
    return `${prefix}${normalized}`;
}
class RuntimeWorkerStorage {
    data;
    index;
    compaction;
    records;
    sessions = new Map();
    liveBytes;
    closed = false;
    constructor(data, index, compaction, records) {
        this.data = data;
        this.index = index;
        this.compaction = compaction;
        this.records = records;
        this.liveBytes = Array.from(records.values()).reduce((sum, record) => sum + record.byteLength, 0);
    }
    static async open(root) {
        let data = null;
        let index = null;
        let compaction = null;
        try {
            data = await openSyncAccessHandle(root, runtimeStorageDataFileName);
            const indexFile = await root.getFileHandle(runtimeStorageIndexFileName, { create: true });
            const indexModifiedAt = (await indexFile.getFile()).lastModified * 1000;
            index = await indexFile.createSyncAccessHandle();
            compaction = await RuntimeStorageCompaction.open(root, data, index);
            const loaded = readRuntimeStorageIndex(index, data.getSize(), indexModifiedAt);
            const storage = new RuntimeWorkerStorage(data, index, compaction, loaded.records);
            if (loaded.migrated) {
                storage.persistIndex();
            }
            storage.compactIfNeeded();
            return storage;
        }
        catch (error) {
            compaction?.close();
            index?.close();
            data?.close();
            throw error;
        }
    }
    close() {
        if (this.closed)
            return;
        this.closed = true;
        this.compaction.close();
        this.index.close();
        this.data.close();
    }
    modifiedAt(itemKey) {
        const record = this.records.get(itemKey);
        if (record === undefined) {
            throw new Error("runtime OPFS file does not exist");
        }
        return record.modifiedAt;
    }
    setModifiedAt(itemKey, modifiedAt) {
        if (!Number.isSafeInteger(modifiedAt) || modifiedAt < 0) {
            throw new Error("invalid file modification time");
        }
        const record = this.records.get(itemKey);
        if (record === undefined) {
            throw new Error("runtime OPFS file does not exist");
        }
        record.modifiedAt = modifiedAt;
        this.persistIndex();
    }
    read(itemKey) {
        const record = this.records.get(itemKey);
        return record === undefined ? new Uint8Array() : readRecord(this.data, record);
    }
    fileSize(itemKey) {
        const record = this.records.get(itemKey);
        if (!record)
            throw new Error("runtime OPFS storage file does not exist");
        return record.byteLength;
    }
    move(from, to) {
        const record = this.records.get(from);
        if (!record)
            throw new Error("runtime OPFS storage file does not exist");
        if (from === to)
            return;
        this.liveBytes -= this.records.get(to)?.byteLength ?? 0;
        this.records.delete(from);
        this.records.set(to, record);
        this.persistIndex();
        this.compactIfNeeded();
    }
    readRange(itemKey, offset, length) {
        const record = this.records.get(itemKey);
        if (record === undefined) {
            throw new Error("runtime OPFS storage file does not exist");
        }
        if (!Number.isSafeInteger(offset) || !Number.isSafeInteger(length) || offset < 0 || length < 0) {
            throw new Error("runtime OPFS storage range is invalid");
        }
        if (offset >= record.byteLength) {
            return new Uint8Array();
        }
        const byteLength = Math.min(length, record.byteLength - offset);
        return readRecord(this.data, { offset: record.offset + offset, byteLength });
    }
    write(itemKey, content) {
        const previous = this.records.get(itemKey);
        if (previous !== undefined && previous.byteLength === content.byteLength && this.matches(previous, content)) {
            this.setModifiedAt(itemKey, Math.max(Date.now() * 1000, previous.modifiedAt + 1));
            return;
        }
        const offset = this.data.getSize();
        writeExact(this.data, content, offset);
        this.data.flush();
        this.publishRecord(itemKey, offset, content.byteLength);
    }
    append(itemKey, content) {
        const previous = this.records.get(itemKey);
        const end = this.data.getSize();
        const offset = previous !== undefined && previous.offset + previous.byteLength === end ? previous.offset : end;
        if (previous !== undefined && offset === end) {
            copyStorageRange(this.data, this.data, previous.offset, offset, previous.byteLength);
        }
        writeExact(this.data, content, offset + (previous?.byteLength ?? 0));
        this.data.flush();
        this.publishRecord(itemKey, offset, (previous?.byteLength ?? 0) + content.byteLength);
    }
    flush(itemKey) {
        if (!this.records.has(itemKey)) {
            throw new Error(`Runtime storage record does not exist: ${itemKey}`);
        }
        this.data.flush();
        this.index.flush();
    }
    exists(itemKey) {
        if (this.records.has(itemKey)) {
            return true;
        }
        const directory = itemKey.endsWith("/") ? itemKey : `${itemKey}/`;
        return Array.from(this.records.keys()).some(key => key.startsWith(directory));
    }
    hasFile(itemKey) {
        return this.records.has(itemKey);
    }
    delete(itemKey, recursive) {
        const directory = itemKey.endsWith("/") ? itemKey : `${itemKey}/`;
        this.records.delete(itemKey);
        if (recursive) {
            for (const key of Array.from(this.records.keys())) {
                if (key.startsWith(directory)) {
                    this.records.delete(key);
                }
            }
        }
        this.liveBytes = Array.from(this.records.values()).reduce((sum, record) => sum + record.byteLength, 0);
        this.persistIndex();
        this.compactIfNeeded();
    }
    list(prefix, path) {
        const root = storageKey(prefix, path);
        const directory = root.endsWith(".") || root.endsWith("/") ? root : `${root}/`;
        const entries = new Map();
        for (const [itemKey, record] of this.records) {
            if (!itemKey.startsWith(directory)) {
                continue;
            }
            const remainder = itemKey.slice(directory.length);
            const separator = remainder.indexOf("/");
            if (separator < 0) {
                const path = itemKey.slice(prefix.length);
                entries.set(path, { path, isDirectory: false, size: record.byteLength });
                continue;
            }
            const path = `${directory}${remainder.slice(0, separator)}`.slice(prefix.length);
            entries.set(path, { path, isDirectory: true, size: 0 });
        }
        return Array.from(entries.values()).sort((left, right) => left.path.localeCompare(right.path));
    }
    createWriteSession(itemKey) {
        const sessionId = `runtime-write-${createRandomUuid()}`;
        this.sessions.set(sessionId, {
            key: itemKey,
            offset: this.data.getSize(),
            byteLength: 0,
        });
        return sessionId;
    }
    writeSessionChunk(sessionId, content) {
        const session = this.requiredSession(sessionId);
        const end = this.data.getSize();
        if (end !== session.offset + session.byteLength) {
            copyStorageRange(this.data, this.data, session.offset, end, session.byteLength);
            session.offset = end;
        }
        writeExact(this.data, content, session.offset + session.byteLength);
        session.byteLength += content.byteLength;
        this.data.flush();
    }
    commitWriteSession(sessionId) {
        const session = this.requiredSession(sessionId);
        this.data.flush();
        this.sessions.delete(sessionId);
        this.publishRecord(session.key, session.offset, session.byteLength);
    }
    discardWriteSession(sessionId) {
        if (!this.sessions.delete(sessionId)) {
            throw new Error("runtime storage write session does not exist");
        }
        this.compactIfNeeded();
    }
    matches(record, content) {
        for (let offset = 0; offset < content.byteLength; offset += 65536) {
            const chunk = content.subarray(offset, offset + 65536);
            const previous = readRecord(this.data, { offset: record.offset + offset, byteLength: chunk.byteLength });
            if (!previous.every((byte, index) => byte === chunk[index]))
                return false;
        }
        return true;
    }
    publishRecord(itemKey, offset, byteLength) {
        const previous = this.records.get(itemKey);
        this.liveBytes += byteLength - (previous?.byteLength ?? 0);
        this.records.set(itemKey, { offset, byteLength, modifiedAt: Math.max(Date.now() * 1000, (previous?.modifiedAt ?? 0) + 1) });
        this.persistIndex();
        this.compactIfNeeded();
    }
    compactIfNeeded() {
        if (this.sessions.size !== 0)
            return;
        const garbage = this.data.getSize() - this.liveBytes;
        if (garbage === 0 || (this.liveBytes !== 0 && garbage < Math.max(16 * 1024 * 1024, this.liveBytes)))
            return;
        try {
            this.records = this.compaction.compact(this.records);
        }
        catch (error) {
            this.close();
            throw error;
        }
    }
    requiredSession(sessionId) {
        const session = this.sessions.get(sessionId);
        if (session === undefined) {
            throw new Error("runtime storage write session does not exist");
        }
        return session;
    }
    persistIndex() {
        const serialized = textEncoder.encode(JSON.stringify({
            version: 2,
            records: Array.from(this.records.entries()),
        }));
        this.index.truncate(0);
        writeExact(this.index, serialized, 0);
        this.index.flush();
    }
}
class RuntimeWorkerArchiveStaging {
    data;
    archives = new Map();
    constructor(data) {
        this.data = data;
    }
    static async open(root) {
        const data = await openSyncAccessHandle(root, archiveStagingDataFileName);
        try {
            data.truncate(0);
            data.flush();
            return new RuntimeWorkerArchiveStaging(data);
        }
        catch (error) {
            data.close();
            throw error;
        }
    }
    close() {
        this.data.close();
    }
    create(archiveId, expectedByteLength) {
        validateArchiveId(archiveId);
        if (!Number.isSafeInteger(expectedByteLength) || expectedByteLength < 0) {
            throw new Error("archive staging byte length is invalid");
        }
        if (this.archives.has(archiveId)) {
            throw new Error("archive staging ID already exists");
        }
        const offset = this.data.getSize();
        const end = offset + expectedByteLength;
        if (!Number.isSafeInteger(end)) {
            throw new Error("archive staging capacity exceeds OPFS numeric range");
        }
        this.data.truncate(end);
        this.data.flush();
        this.archives.set(archiveId, {
            offset,
            expectedByteLength,
            byteLength: 0,
            sealed: false,
            fileReference: null,
        });
    }
    createExport(archiveId) {
        validateArchiveId(archiveId);
        if (this.archives.has(archiveId)) {
            throw new Error("archive staging ID already exists");
        }
        this.archives.set(archiveId, {
            offset: this.data.getSize(), expectedByteLength: null,
            byteLength: 0, sealed: false, fileReference: null,
        });
    }
    writeExport(archiveId, offset, content) {
        const archive = this.requiredArchive(archiveId);
        if (archive.sealed || archive.expectedByteLength !== null) {
            throw new Error("archive is not an active snapshot export");
        }
        if (!Number.isSafeInteger(offset) || offset < 0 || offset > archive.byteLength || content.byteLength > 65536) {
            throw new Error("snapshot export write range is invalid");
        }
        const end = offset + content.byteLength;
        if (!Number.isSafeInteger(archive.offset + end)) {
            throw new Error("snapshot export exceeds OPFS numeric range");
        }
        if (end > archive.byteLength && archive.offset + archive.byteLength !== this.data.getSize()) {
            throw new Error("snapshot export cannot grow across another archive extent");
        }
        writeExact(this.data, content, archive.offset + offset);
        archive.byteLength = Math.max(archive.byteLength, end);
    }
    fileReference(archiveId) {
        const archive = this.requiredArchive(archiveId);
        if (!archive.sealed) {
            throw new Error("snapshot export must be sealed before saving");
        }
        if (archive.fileReference === null) {
            const reference = callMainHost("archiveStaging", "openExportFile", [
                runtimeIdentityId, archive.offset, archive.byteLength,
            ]);
            if (typeof reference !== "string") {
                throw new Error("snapshot export host returned an invalid file reference");
            }
            archive.fileReference = reference;
        }
        return archive.fileReference;
    }
    append(archiveId, content) {
        const archive = this.requiredArchive(archiveId);
        if (archive.sealed) {
            throw new Error("archive staging upload is already sealed");
        }
        if (archive.expectedByteLength === null) {
            throw new Error("snapshot exports require ranged writes");
        }
        if (content.byteLength > archive.expectedByteLength - archive.byteLength) {
            throw new Error("archive staging upload exceeds its declared byte length");
        }
        writeExact(this.data, content, archive.offset + archive.byteLength);
        archive.byteLength += content.byteLength;
    }
    seal(archiveId) {
        const archive = this.requiredArchive(archiveId);
        if (archive.sealed) {
            return archive.byteLength;
        }
        if (archive.expectedByteLength !== null && archive.byteLength !== archive.expectedByteLength) {
            throw new Error("archive staging upload does not match its declared byte length");
        }
        this.data.flush();
        archive.sealed = true;
        return archive.byteLength;
    }
    read(archiveId, offset, length) {
        const archive = this.requiredArchive(archiveId);
        if (!archive.sealed) {
            throw new Error("archive staging upload is not sealed");
        }
        if (!Number.isSafeInteger(offset) || !Number.isSafeInteger(length) || offset < 0 || length < 0) {
            throw new Error("archive staging range is invalid");
        }
        if (offset > archive.byteLength) {
            throw new Error("archive staging range starts after the sealed archive");
        }
        const byteLength = Math.min(length, archive.byteLength - offset);
        return readRecord(this.data, { offset: archive.offset + offset, byteLength });
    }
    remove(archiveId) {
        const archive = this.requiredArchive(archiveId);
        if (archive.fileReference !== null) {
            callMainHost("archiveStaging", "releaseExportFile", [archive.fileReference]);
        }
        this.archives.delete(archiveId);
        if (this.archives.size === 0) {
            this.data.truncate(0);
            this.data.flush();
        }
    }
    requiredArchive(archiveId) {
        validateArchiveId(archiveId);
        const archive = this.archives.get(archiveId);
        if (archive === undefined) {
            throw new Error("archive staging ID does not exist");
        }
        return archive;
    }
}
async function openSyncAccessHandle(root, fileName) {
    const handle = await root.getFileHandle(fileName, { create: true });
    return handle.createSyncAccessHandle();
}
function readRuntimeStorageIndex(handle, dataSize, indexModifiedAt) {
    const indexSize = handle.getSize();
    if (indexSize === 0) {
        return { records: new Map(), migrated: false };
    }
    const bytes = new Uint8Array(indexSize);
    if (handle.read(bytes, { at: 0 }) !== indexSize) {
        throw new Error("runtime OPFS index could not be read completely");
    }
    const parsed = JSON.parse(textDecoder.decode(bytes));
    if (!Array.isArray(parsed.records)) {
        throw new Error("runtime OPFS index is invalid");
    }
    if (parsed.version !== undefined && parsed.version !== 2) {
        throw new Error("runtime OPFS index version is unsupported");
    }
    const records = new Map();
    for (const entry of parsed.records) {
        if (!Array.isArray(entry) || entry.length !== 2 || typeof entry[0] !== "string") {
            throw new Error("runtime OPFS index entry is invalid");
        }
        const record = entry[1];
        if (!isValidStorageRecord(record, dataSize)) {
            throw new Error("runtime OPFS index record is invalid");
        }
        if (parsed.version === undefined) {
            record.modifiedAt = indexModifiedAt;
        }
        if (!Number.isSafeInteger(record.modifiedAt) || record.modifiedAt < 0) {
            throw new Error("runtime OPFS index file metadata is invalid");
        }
        records.set(entry[0], { offset: record.offset, byteLength: record.byteLength, modifiedAt: record.modifiedAt });
    }
    return { records, migrated: parsed.version === undefined };
}
function isValidStorageRecord(value, dataSize) {
    return Number.isSafeInteger(value.offset) &&
        Number.isSafeInteger(value.byteLength) &&
        value.offset >= 0 &&
        value.byteLength >= 0 &&
        value.offset + value.byteLength <= dataSize;
}
function readRecord(handle, record) {
    const bytes = new Uint8Array(record.byteLength);
    if (record.byteLength > 0 && handle.read(bytes, { at: record.offset }) !== record.byteLength) {
        throw new Error("OPFS data record could not be read completely");
    }
    return bytes;
}
function writeExact(handle, content, offset) {
    if (!Number.isSafeInteger(offset) || offset < 0) {
        throw new Error("OPFS write offset is invalid");
    }
    if (content.byteLength > 0 && handle.write(content, { at: offset }) !== content.byteLength) {
        throw new Error("OPFS data record could not be written completely");
    }
}
function validateArchiveId(archiveId) {
    if (!/^[A-Za-z0-9_-]+$/.test(archiveId)) {
        throw new Error("archive staging ID is invalid");
    }
}
function postWorkerMessage(message, transferables = []) {
    const post = workerGlobal.postMessage;
    post.call(workerGlobal, message, transferables);
}
function errorMessage(error) {
    return error instanceof Error ? `${String(error)}\n${error.stack ?? ""}`.trim() : String(error);
}
