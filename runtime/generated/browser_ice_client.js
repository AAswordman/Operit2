export function createBrowserIceClient() {
    const sessions = new Map();
    function startIce(id, urls, offer, message, state, description, writable) {
        const host = globalThis.__operitHost.ice;
        if (typeof Atomics.waitAsync !== "function")
            throw new Error("Browser ICE requires asynchronous shared-memory wakeups");
        const signal = new Int32Array(new SharedArrayBuffer(4));
        const entry = { live: true, host, signal, answer: null, rejectAnswer: null };
        host.start(id, urls, offer ?? null, signal.buffer);
        sessions.set(id, entry);
        (async () => {
            try {
                while (entry.live) {
                    const generation = Atomics.load(signal, 0);
                    let events;
                    do {
                        events = host.poll(id);
                        for (const [kind, value] of events) {
                            if (!entry.live)
                                return;
                            switch (kind) {
                                case 'message':
                                    message(value);
                                    break;
                                case 'description':
                                    description(value);
                                    break;
                                case 'writable':
                                    writable();
                                    break;
                                case 'answered':
                                    entry.answer?.();
                                    entry.answer = entry.rejectAnswer = null;
                                    break;
                                case 'state':
                                    state(value);
                                    if (value === 2) {
                                        entry.rejectAnswer?.(new Error('ICE channel closed'));
                                        entry.answer = entry.rejectAnswer = null;
                                    }
                                    break;
                                default: throw new Error('Unknown ICE event');
                            }
                        }
                    } while (entry.live && events.length === 32);
                    if (!entry.live)
                        return;
                    await Atomics.waitAsync(signal, 0, generation).value;
                }
            }
            catch (_) {
                if (entry.live) {
                    state(2);
                    entry.rejectAnswer?.(new Error('ICE Host failed'));
                }
            }
        })();
    }
    function answerIce(id, description) {
        return new Promise((resolve, reject) => {
            const entry = sessions.get(id);
            if (!entry || entry.answer) {
                reject(new Error('ICE session closed or answer already pending'));
                return;
            }
            entry.answer = resolve;
            entry.rejectAnswer = reject;
            try {
                entry.host.answer(id, description);
            }
            catch (error) {
                entry.answer = entry.rejectAnswer = null;
                reject(error);
            }
        });
    }
    function sendIce(id, bytes) {
        const entry = sessions.get(id);
        if (!entry)
            throw new Error('ICE session closed');
        return entry.host.send(id, bytes);
    }
    function bufferedIce(id) {
        return sessions.get(id)?.host.buffered(id) ?? 0;
    }
    function closeIce(id) {
        const entry = sessions.get(id);
        if (!entry)
            return;
        entry.live = false;
        entry.rejectAnswer?.(new Error('ICE session closed'));
        try {
            entry.host.close(id);
        }
        finally {
            Atomics.add(entry.signal, 0, 1);
            Atomics.notify(entry.signal, 0);
            sessions.delete(id);
        }
    }
    return { startIce, answerIce, sendIce, bufferedIce, closeIce };
}
