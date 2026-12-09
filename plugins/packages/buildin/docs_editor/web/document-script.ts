type Request = { operationId: string; input: unknown; options?: unknown };
type Message = { id: number; request: Request } | { value: unknown } | { error: string };

/** Runs JavaScript away from the WebView bridge and relays document API calls. */
export async function runDocumentScript(code: string, invoke: (request: Request) => unknown): Promise<unknown> {
  const source = `
    const pending = new Map();
    let sequence = 0;
    onmessage = ({ data }) => {
      const reply = pending.get(data.id);
      pending.delete(data.id);
      if (data.error !== undefined) reply?.reject(new Error(data.error));
      else reply?.resolve(data.value);
    };
    const method = operationId => new Proxy((input = {}, options) => new Promise((resolve, reject) => {
      const id = ++sequence;
      postMessage({ id, request: { operationId, input, options } });
      pending.set(id, { resolve, reject });
    }), { get: (_, key) => method(operationId ? operationId + '.' + key : key) });
    (async (doc) => {
      'use strict';
      ${code}
    })(method('')).then(value => postMessage({ value }), error => postMessage({ error: String(error) }))
      .catch(error => postMessage({ error: String(error) }));`;
  const url = URL.createObjectURL(new Blob([source], { type: 'text/javascript' }));
  let worker: Worker | undefined;
  let timeout: ReturnType<typeof setTimeout> | undefined;
  try {
    const running = new Worker(url);
    worker = running;
    return await new Promise((resolve, reject) => {
      timeout = setTimeout(() => reject(new Error('Word script timed out. Read the document before retrying.')), 15000);
      running.onerror = event => reject(new Error(event.message || 'Word script could not run'));
      running.onmessage = ({ data }: MessageEvent<Message>) => {
        if ('error' in data) reject(new Error(data.error));
        else if ('value' in data) resolve(data.value);
        else {
          try {
            running.postMessage({ id: data.id, value: invoke(data.request) });
          } catch (error) {
            running.postMessage({ id: data.id, error: String(error) });
          }
        }
      };
    });
  } finally {
    clearTimeout(timeout);
    worker?.terminate();
    URL.revokeObjectURL(url);
  }
}
