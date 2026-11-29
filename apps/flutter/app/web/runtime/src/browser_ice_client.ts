// Core runs in a worker; DOM WebRTC belongs to the existing main-thread Host bridge.
import type { createBrowserIceHost } from "./browser_ice.js";
type BrowserIceHost = ReturnType<typeof createBrowserIceHost>;
interface ClientSession {
    live: boolean;
    host: BrowserIceHost;
    signal: Int32Array;
    answer: (() => void) | null;
    rejectAnswer: ((error: Error) => void) | null;
}

/** Creates worker-owned callbacks around the main-thread ICE Host. */
export function createBrowserIceClient() {
const sessions = new Map<number, ClientSession>();

/** Starts UI-owned ICE and forwards event-driven notifications to the Rust worker. */
function startIce(id: number, urls: string[], offer: string | undefined,
    message: (bytes: Uint8Array) => void, state: (value: number) => void,
    description: (sdp: string) => void, writable: () => void): void {
    const host = (globalThis as typeof globalThis & {__operitHost: {ice: BrowserIceHost}}).__operitHost.ice;
    if (typeof Atomics.waitAsync !== "function") throw new Error("Browser ICE requires asynchronous shared-memory wakeups");
    const signal = new Int32Array(new SharedArrayBuffer(4));
    const entry: ClientSession = {live: true, host, signal, answer: null, rejectAnswer: null};
    host.start(id, urls, offer ?? null, signal.buffer);
    sessions.set(id, entry);
    (async () => {
        try {
            while (entry.live) {
                const generation = Atomics.load(signal, 0);
                let events: ReturnType<BrowserIceHost["poll"]>;
                do {
                    events = host.poll(id);
                    for (const [kind, value] of events) {
                        if (!entry.live) return;
                        switch (kind) {
                            case 'message': message(value as Uint8Array); break;
                            case 'description': description(value as string); break;
                            case 'writable': writable(); break;
                            case 'answered': entry.answer?.(); entry.answer = entry.rejectAnswer = null; break;
                            case 'state':
                                state(value as number);
                                if (value === 2) {
                                    entry.rejectAnswer?.(new Error('ICE channel closed'));
                                    entry.answer = entry.rejectAnswer = null;
                                }
                                break;
                            default: throw new Error('Unknown ICE event');
                        }
                    }
                } while (entry.live && events.length === 32);
                if (!entry.live) return;
                await Atomics.waitAsync(signal, 0, generation).value;
            }
        } catch (_) {
            if (entry.live) { state(2); entry.rejectAnswer?.(new Error('ICE Host failed')); }
        }
    })();
}

/** Applies an answer and resolves when the main-thread Host has installed it. */
function answerIce(id: number, description: string): Promise<void> {
    return new Promise<void>((resolve, reject) => {
        const entry = sessions.get(id);
        if (!entry || entry.answer) { reject(new Error('ICE session closed or answer already pending')); return; }
        entry.answer = resolve;
        entry.rejectAnswer = reject;
        try { entry.host.answer(id, description); }
        catch (error) { entry.answer = entry.rejectAnswer = null; reject(error); }
    });
}

/** Sends a bounded chunk without placing browser objects in shared Core futures. */
function sendIce(id: number, bytes: Uint8Array): boolean {
    const entry = sessions.get(id);
    if (!entry) throw new Error('ICE session closed');
    return entry.host.send(id, bytes);
}

/** Reads output progress without exposing a browser object across the worker bridge. */
function bufferedIce(id: number): number {
    return sessions.get(id)?.host.buffered(id) ?? 0;
}

/** Stops notifications before Rust releases callbacks and wakes pending promises. */
function closeIce(id: number): void {
    const entry = sessions.get(id);
    if (!entry) return;
    entry.live = false;
    entry.rejectAnswer?.(new Error('ICE session closed'));
    try { entry.host.close(id); }
    finally {
        Atomics.add(entry.signal, 0, 1);
        Atomics.notify(entry.signal, 0);
        sessions.delete(id);
    }
}

return {startIce, answerIce, sendIce, bufferedIce, closeIce};
}
