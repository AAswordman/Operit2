import { MessagePack } from "./operit_messagepack.js";
export const javascriptFrame = { hostCall: 1, hostResult: 2, result: 3, error: 4 };
const headerBytes = 24, frameBytes = 65_536;
const { load, store, notify, add } = Atomics;
export class JavaScriptTransport {
    buffer;
    control;
    header;
    bytes;
    seen = 0;
    constructor(buffer, control) {
        this.buffer = buffer;
        this.control = control;
        this.header = new Int32Array(buffer, 0, headerBytes / 4);
        this.bytes = new Uint8Array(buffer, headerBytes);
    }
    static create(control) {
        return new JavaScriptTransport(new SharedArrayBuffer(headerBytes + frameBytes), control);
    }
    signal() {
        add(this.control, 0, 1);
        notify(this.control, 0);
    }
    *until(ready) {
        for (;;) {
            const version = load(this.control, 0);
            if (load(this.control, 1) !== 0)
                throw new Error("JavaScript execution was interrupted");
            const deadline = (load(this.control, 2) >>> 0) + (load(this.control, 3) >>> 0) * 0x1_0000_0000;
            const remaining = deadline === 0 ? Infinity : deadline - Date.now();
            if (remaining <= 0)
                throw new Error("JavaScript execution deadline expired");
            if (ready())
                return;
            yield [version, remaining];
        }
    }
    *sending(kind, value) {
        const encoded = MessagePack.encode(value);
        for (let offset = 0; offset < encoded.byteLength; offset += frameBytes) {
            const chunk = encoded.subarray(offset, offset + frameBytes);
            this.bytes.set(chunk);
            store(this.header, 0, kind);
            store(this.header, 1, chunk.byteLength);
            store(this.header, 2, offset + chunk.byteLength === encoded.byteLength ? 1 : 0);
            const sequence = add(this.header, 5, 1) + 1;
            this.seen = sequence;
            store(this.header, 3, sequence);
            this.signal();
            yield* this.until(() => load(this.header, 4) === sequence);
        }
    }
    *receiving() {
        const chunks = [];
        let length = 0;
        let kind = 0;
        for (;;) {
            yield* this.until(() => load(this.header, 3) !== this.seen);
            const sequence = load(this.header, 3);
            const nextKind = load(this.header, 0);
            const byteLength = load(this.header, 1);
            const final = load(this.header, 2) === 1;
            if (byteLength <= 0 || byteLength > frameBytes || (kind !== 0 && nextKind !== kind)) {
                throw new Error("Invalid JavaScript worker transport frame");
            }
            kind = nextKind;
            chunks.push(this.bytes.slice(0, byteLength));
            length += byteLength;
            this.seen = sequence;
            store(this.header, 4, sequence);
            this.signal();
            if (final)
                break;
        }
        const encoded = new Uint8Array(length);
        let offset = 0;
        for (const chunk of chunks) {
            encoded.set(chunk, offset);
            offset += chunk.byteLength;
        }
        return { kind, value: MessagePack.decode(encoded) };
    }
    blocking(operation) {
        for (;;) {
            const next = operation.next();
            if (next.done === true)
                return next.value;
            Atomics.wait(this.control, 0, ...next.value);
        }
    }
    async cooperative(operation) {
        for (;;) {
            const next = operation.next();
            if (next.done === true)
                return next.value;
            await Atomics.waitAsync(this.control, 0, ...next.value).value;
        }
    }
    send(kind, value) { this.blocking(this.sending(kind, value)); }
    receive() { return this.blocking(this.receiving()); }
    sendAsync(kind, value) { return this.cooperative(this.sending(kind, value)); }
    receiveAsync() { return this.cooperative(this.receiving()); }
}
