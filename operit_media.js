// The page owns VFS access. Its service worker supplies seekable media responses.
(() => {
  const prefix = "__operit_media__/";
  if (typeof document !== "undefined") {
    const files = new Map();
    let ready;

    /** Activate only when the first local media element needs a streaming URL. */
    async function connect() {
      const workers = navigator.serviceWorker;
      await workers.register(new URL("operit_media.js", document.baseURI));
      await workers.ready;
      if (!workers.controller) {
        await new Promise(resolve => workers.addEventListener("controllerchange", resolve, { once: true }));
      }
      workers.addEventListener("message", async event => {
        if (event.data?.type !== "operit-media") return;
        const { url, range, start, end } = event.data;
        const port = event.ports[0];
        const file = files.get(url);
        try {
          if (!file) throw new Error("Media closed");
          const value = start === undefined ? file.describe(range) : await file.read(start, end);
          port.postMessage({ value });
        } catch (error) {
          port.postMessage({ error: String(error) });
        } finally {
          port.close();
        }
      });
    }

    globalThis.operitMedia = {
      /** Publish an opaque address, keeping the path and credentials in the page. */
      async open(extension, describe, read) {
        ready ??= connect();
        await ready;
        const url = new URL(prefix + crypto.randomUUID() + "." + extension, document.baseURI).href;
        files.set(url, { describe, read });
        return url;
      },
      /** Release the retained callbacks as soon as the preview closes. */
      close(url) {
        files.delete(url);
      },
    };
    return;
  }

  self.addEventListener("activate", event => event.waitUntil(self.clients.claim()));
  const root = new URL(prefix, self.registration.scope).href;
  self.addEventListener("fetch", event => {
    if (event.request.url.startsWith(root)) event.respondWith(serve(event));
  });

  /** Ask the requesting tab for one response descriptor or one bounded byte block. */
  function request(client, url, args) {
    return new Promise((resolve, reject) => {
      const { port1, port2 } = new MessageChannel();
      const timer = setTimeout(() => {
        port1.close();
        reject(new Error("Media source timed out"));
      }, 120000);
      port1.onmessage = ({ data }) => {
        clearTimeout(timer);
        port1.close();
        if (data.error) reject(new Error(data.error));
        else resolve(data.value);
      };
      client.postMessage({ type: "operit-media", url, ...args }, [port2]);
    });
  }

  /** Let browser backpressure and cancellation control the number of peer reads. */
  async function serve(event) {
    const { method, url, headers } = event.request;
    if (method !== "GET" && method !== "HEAD") return new Response(null, { status: 405 });
    const client = await self.clients.get(event.clientId);
    if (!client) return new Response(null, { status: 404 });
    const info = await request(client, url, { range: headers.get("Range") });
    let start = info.start;
    const end = info.end;
    let cancelled = false;
    const body = method === "HEAD" || start > end ? null : new ReadableStream({
      async pull(controller) {
        const bytes = await request(client, url, { start, end });
        if (cancelled) return;
        controller.enqueue(bytes);
        start += bytes.length;
        if (start > end) controller.close();
      },
      cancel() { cancelled = true; },
    });
    return new Response(body, info);
  }
})();
