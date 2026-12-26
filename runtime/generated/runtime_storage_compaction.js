export const storageCompactionFiles = new Set([
    "operit_runtime_storage.compact.data",
    "operit_runtime_storage.compact.index",
    "operit_runtime_storage.compact.ready",
]);
export function copyStorageRange(source, target, sourceOffset, targetOffset, length) {
    const buffer = new Uint8Array(Math.min(length, 65536));
    for (let copied = 0; copied < length; copied += buffer.byteLength) {
        const chunk = buffer.subarray(0, Math.min(buffer.byteLength, length - copied));
        if (source.read(chunk, { at: sourceOffset + copied }) !== chunk.byteLength ||
            target.write(chunk, { at: targetOffset + copied }) !== chunk.byteLength) {
            throw new Error("Incomplete OPFS storage copy");
        }
    }
}
export class RuntimeStorageCompaction {
    data;
    index;
    packedData;
    packedIndex;
    ready;
    closed = false;
    constructor(data, index, packedData, packedIndex, ready) {
        this.data = data;
        this.index = index;
        this.packedData = packedData;
        this.packedIndex = packedIndex;
        this.ready = ready;
    }
    static async open(root, data, index) {
        const opened = [];
        try {
            for (const name of storageCompactionFiles) {
                const file = await root.getFileHandle(name, { create: true });
                opened.push(await file.createSyncAccessHandle());
            }
            const journal = new RuntimeStorageCompaction(data, index, opened[0], opened[1], opened[2]);
            journal.recover();
            return journal;
        }
        catch (error) {
            for (const file of opened)
                file.close();
            throw error;
        }
    }
    compact(records) {
        const packed = new Map();
        let offset = 0;
        for (const [key, record] of records) {
            copyStorageRange(this.data, this.packedData, record.offset, offset, record.byteLength);
            packed.set(key, { ...record, offset });
            offset += record.byteLength;
        }
        this.packedData.truncate(offset);
        this.packedData.flush();
        const bytes = new TextEncoder().encode(JSON.stringify({ version: 2, records: Array.from(packed) }));
        if (this.packedIndex.write(bytes, { at: 0 }) !== bytes.byteLength) {
            throw new Error("Incomplete OPFS compaction index");
        }
        this.packedIndex.truncate(bytes.byteLength);
        this.packedIndex.flush();
        if (this.ready.write(Uint8Array.of(1), { at: 0 }) !== 1) {
            throw new Error("Incomplete OPFS compaction commit");
        }
        this.ready.flush();
        this.recover();
        return packed;
    }
    recover() {
        if (this.ready.getSize() !== 0) {
            const marker = new Uint8Array(1);
            if (this.ready.getSize() !== 1 || this.ready.read(marker, { at: 0 }) !== 1 || marker[0] !== 1) {
                throw new Error("Invalid OPFS compaction commit");
            }
            this.replace(this.packedData, this.data);
            this.replace(this.packedIndex, this.index);
            this.ready.truncate(0);
            this.ready.flush();
        }
        this.packedData.truncate(0);
        this.packedData.flush();
        this.packedIndex.truncate(0);
        this.packedIndex.flush();
    }
    replace(source, target) {
        copyStorageRange(source, target, 0, 0, source.getSize());
        target.truncate(source.getSize());
        target.flush();
    }
    close() {
        if (this.closed)
            return;
        this.closed = true;
        this.ready.close();
        this.packedIndex.close();
        this.packedData.close();
    }
}
export async function recoverRuntimeStorageCompaction(root) {
    const markerFile = await root.getFileHandle("operit_runtime_storage.compact.ready", { create: false });
    const marker = await markerFile.createSyncAccessHandle();
    let committed;
    try {
        committed = marker.getSize() !== 0;
    }
    finally {
        marker.close();
    }
    if (!committed) {
        for (const name of ["operit_runtime_storage.compact.data", "operit_runtime_storage.compact.index"]) {
            const file = await (await root.getFileHandle(name, { create: true })).createSyncAccessHandle();
            try {
                file.truncate(0);
                file.flush();
            }
            finally {
                file.close();
            }
        }
        return;
    }
    const opened = [];
    let journal = null;
    try {
        for (const name of ["operit_runtime_storage.data", "operit_runtime_storage.index"]) {
            const file = await root.getFileHandle(name, { create: false });
            opened.push(await file.createSyncAccessHandle());
        }
        journal = await RuntimeStorageCompaction.open(root, opened[0], opened[1]);
    }
    finally {
        journal?.close();
        for (const file of opened)
            file.close();
    }
}
