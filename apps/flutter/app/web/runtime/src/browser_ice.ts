/** Cloneable notifications from UI-owned WebRTC to the Core worker. */
type IceEvent = [string, string | number | Uint8Array | null];
interface IceEntry {
  peer: RTCPeerConnection;
  channel: RTCDataChannel;
  signal: Int32Array;
  events: IceEvent[];
  live: boolean;
  wakeGather: () => void;
}

/** Owns DOM WebRTC while the Core worker receives only byte arrays and SDP strings. */
export function createBrowserIceHost() {
  const sessions = new Map<number, IceEntry>();

  /** Signals queued events without polling or blocking the main browser thread. */
  function emit(entry: IceEntry, event: IceEvent): void {
    if (!entry.live) return;
    if (entry.events.length >= 512) {
      entry.events = [["state", 2]];
      entry.channel.close();
    } else {
      entry.events.push(event);
    }
    Atomics.add(entry.signal, 0, 1);
    Atomics.notify(entry.signal, 0);
  }

  /** Detaches callbacks and cancels gathering before destroying the session. */
  function close(id: number): void {
    const entry = sessions.get(id);
    if (entry === undefined) return;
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

  // A disappearing page must wake its worker's pending I/O before its RTC objects disappear.
  globalThis.addEventListener("pagehide", () => { for (const id of sessions.keys()) close(id); });

  return {
    /** Creates a reliable ordered channel, using shared memory solely for wakeups. */
    start(id: number, urls: string[], offer: string | null, signal: SharedArrayBuffer): void {
      if (sessions.size >= 128 || sessions.has(id)) throw new Error("Browser ICE session limit reached");
      const peer = new RTCPeerConnection({iceServers: urls.map(url => ({urls: url}))});
      let channel: RTCDataChannel;
      try { channel = peer.createDataChannel("operit-link", {negotiated: true, id: 0, ordered: true}); }
      catch (error) { peer.close(); throw error; }
      const entry: IceEntry = {peer, channel, signal: new Int32Array(signal), events: [], live: true, wakeGather: () => {}};
      sessions.set(id, entry);
      channel.binaryType = "arraybuffer";
      channel.bufferedAmountLowThreshold = 0;
      channel.onopen = () => emit(entry, ["state", 1]);
      channel.onclose = channel.onerror = () => emit(entry, ["state", 2]);
      channel.onbufferedamountlow = () => emit(entry, ["writable", null]);
      channel.onmessage = event => {
        if (!(event.data instanceof ArrayBuffer) || event.data.byteLength > 16384) {
          emit(entry, ["state", 2]); channel.close(); return;
        }
        emit(entry, ["message", new Uint8Array(event.data)]);
      };
      peer.onconnectionstatechange = () => {
        if (["closed", "failed"].includes(peer.connectionState)) emit(entry, ["state", 2]);
      };
      const gathered = new Promise<void>(resolve => {
        entry.wakeGather = resolve;
        peer.onicegatheringstatechange = () => { if (peer.iceGatheringState === "complete") resolve(); };
      });
      void (async () => {
        try {
          if (offer !== null) await peer.setRemoteDescription({type: "offer", sdp: offer});
          if (!entry.live) return;
          const local = offer === null ? await peer.createOffer() : await peer.createAnswer();
          if (!entry.live) return;
          await peer.setLocalDescription(local);
          if (peer.iceGatheringState !== "complete") {
            let timer: ReturnType<typeof setTimeout>;
            await Promise.race([gathered, new Promise<void>(resolve => { timer = setTimeout(resolve, 1500); })]);
            clearTimeout(timer!);
          }
          if (entry.live) emit(entry, ["description", peer.localDescription!.sdp]);
        } catch (_) { emit(entry, ["state", 2]); }
      })();
    },
    /** Returns queued cloneable events after a shared-memory wakeup. */
    poll(id: number): IceEvent[] {
      const entry = sessions.get(id);
      if (entry === undefined) throw new Error("ICE session closed");
      return entry.events.splice(0, 32);
    },
    /** Applies an answer and reports completion asynchronously. */
    answer(id: number, sdp: string): void {
      const entry = sessions.get(id);
      if (entry === undefined) throw new Error("ICE session closed");
      void entry.peer.setRemoteDescription({type: "answer", sdp})
        .then(() => emit(entry, ["answered", null]), () => emit(entry, ["state", 2]));
    },
    /** Bounds SCTP output while retaining binary payloads across the worker bridge. */
    send(id: number, bytes: Uint8Array): boolean {
      const entry = sessions.get(id);
      if (entry === undefined || entry.channel.readyState !== "open") throw new Error("ICE channel closed");
      if (bytes.length > 16384) throw new Error("ICE chunk exceeds limit");
      if (entry.channel.bufferedAmount > 256 * 1024) return false;
      entry.channel.send(bytes as Uint8Array<ArrayBuffer>);
      return true;
    },
    /** Reports outstanding output before the Rust owner releases a one-shot pairing channel. */
    buffered(id: number): number { return sessions.get(id)?.channel.bufferedAmount ?? 0; },
    close,
  };
}
