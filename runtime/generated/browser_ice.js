export function createBrowserIceHost() {
    const sessions = new Map();
    function emit(entry, event) {
        if (!entry.live)
            return;
        if (entry.events.length >= 512) {
            entry.events = [["state", 2]];
            entry.channel.close();
        }
        else {
            entry.events.push(event);
        }
        Atomics.add(entry.signal, 0, 1);
        Atomics.notify(entry.signal, 0);
    }
    function close(id) {
        const entry = sessions.get(id);
        if (entry === undefined)
            return;
        entry.live = false;
        entry.wakeGather();
        entry.peer.onicegatheringstatechange = entry.peer.onconnectionstatechange = null;
        entry.channel.onopen = entry.channel.onclose = entry.channel.onerror = null;
        entry.channel.onmessage = entry.channel.onbufferedamountlow = null;
        entry.channel.close();
        entry.peer.close();
        Atomics.add(entry.signal, 0, 1);
        Atomics.notify(entry.signal, 0);
        sessions.delete(id);
    }
    globalThis.addEventListener("pagehide", () => { for (const id of sessions.keys())
        close(id); });
    return {
        start(id, urls, offer, signal) {
            if (sessions.size >= 128 || sessions.has(id))
                throw new Error("Browser ICE session limit reached");
            const peer = new RTCPeerConnection({ iceServers: urls.map(url => ({ urls: url })) });
            let channel;
            try {
                channel = peer.createDataChannel("operit-link", { negotiated: true, id: 0, ordered: true });
            }
            catch (error) {
                peer.close();
                throw error;
            }
            const entry = { peer, channel, signal: new Int32Array(signal), events: [], live: true, wakeGather: () => { } };
            sessions.set(id, entry);
            channel.binaryType = "arraybuffer";
            channel.bufferedAmountLowThreshold = 0;
            channel.onopen = () => emit(entry, ["state", 1]);
            channel.onclose = channel.onerror = () => emit(entry, ["state", 2]);
            channel.onbufferedamountlow = () => emit(entry, ["writable", null]);
            channel.onmessage = event => {
                if (!(event.data instanceof ArrayBuffer) || event.data.byteLength > 16384) {
                    emit(entry, ["state", 2]);
                    channel.close();
                    return;
                }
                emit(entry, ["message", new Uint8Array(event.data)]);
            };
            peer.onconnectionstatechange = () => {
                if (["closed", "failed"].includes(peer.connectionState))
                    emit(entry, ["state", 2]);
            };
            const gathered = new Promise(resolve => {
                entry.wakeGather = resolve;
                peer.onicegatheringstatechange = () => { if (peer.iceGatheringState === "complete")
                    resolve(); };
            });
            void (async () => {
                try {
                    if (offer !== null)
                        await peer.setRemoteDescription({ type: "offer", sdp: offer });
                    if (!entry.live)
                        return;
                    const local = offer === null ? await peer.createOffer() : await peer.createAnswer();
                    if (!entry.live)
                        return;
                    await peer.setLocalDescription(local);
                    if (peer.iceGatheringState !== "complete") {
                        let timer;
                        await Promise.race([gathered, new Promise(resolve => { timer = setTimeout(resolve, 1500); })]);
                        clearTimeout(timer);
                    }
                    if (entry.live)
                        emit(entry, ["description", peer.localDescription.sdp]);
                }
                catch (_) {
                    emit(entry, ["state", 2]);
                }
            })();
        },
        poll(id) {
            const entry = sessions.get(id);
            if (entry === undefined)
                throw new Error("ICE session closed");
            return entry.events.splice(0, 32);
        },
        answer(id, sdp) {
            const entry = sessions.get(id);
            if (entry === undefined)
                throw new Error("ICE session closed");
            void entry.peer.setRemoteDescription({ type: "answer", sdp })
                .then(() => emit(entry, ["answered", null]), () => emit(entry, ["state", 2]));
        },
        send(id, bytes) {
            const entry = sessions.get(id);
            if (entry === undefined || entry.channel.readyState !== "open")
                throw new Error("ICE channel closed");
            if (bytes.length > 16384)
                throw new Error("ICE chunk exceeds limit");
            if (entry.channel.bufferedAmount > 256 * 1024)
                return false;
            entry.channel.send(bytes);
            return true;
        },
        buffered(id) { return sessions.get(id)?.channel.bufferedAmount ?? 0; },
        close,
    };
}
