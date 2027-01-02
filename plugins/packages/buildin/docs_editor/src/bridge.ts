import type { ComposeDslContext, ComposeWebViewController } from "../../../../types/v201/compose-dsl";
import { channel, text, type Command, type DocumentInfo, type Reply } from "./protocol";
import { documentSession } from "./session";
import { documentStorage } from "./storage";

/** Connects one WebView to the document tools, storage transaction and room. */
export function editorBridge(ctx: ComposeDslContext, controller: ComposeWebViewController, info: DocumentInfo,
  locale: string, tab: boolean, setDirty: (dirty: boolean) => void) {
  const storage = documentStorage(info, locale, options => ctx.saveFile(options));
  const session = documentSession(info, controller);
  let active = true;
  let registered = false;
  let commandInFlight = false;
  let sequence = 0;
  const quotedRequests = new Set<string>();
  let unregister: (() => void) | undefined;

  /** Releases the tool registration and the session exactly once per tab. */
  function close() {
    if (!active) return;
    active = false;
    storage.close();
    unregister?.();
    void session.close().catch(ctx.reportError);
    if (registered) void ToolPkg.ipc.call(channel.registry, { kind: "unregister", id: info.id }).catch(ctx.reportError);
    void controller.removeJavascriptInterface("OfficeHost").catch(ctx.reportError);
  }

  /** Publishes the bridge methods after binding the chat command handler. */
  async function install() {
    if (tab) unregister = ToolPkg.ipc.on<Command, unknown>(channel.editor, async command => {
      if (!active || commandInFlight) throw new Error("Office editor is busy or closed");
      commandInFlight = true;
      const key = `${++sequence}`;
      try {
        const accepted = await controller.evaluateJavascript<boolean>(`Boolean(window.OfficeEditor?.submit(${JSON.stringify(key)},${JSON.stringify(command)}))`);
        if (accepted !== true) throw new Error("Office editor is not ready");
        const deadline = Date.now() + (command.kind === "save" ? 300000 : 25000);
        while (active && Date.now() < deadline) {
          const result = await controller.evaluateJavascript<Reply | string | null>(`window.OfficeEditor.result(${JSON.stringify(key)})`);
          if (result) {
            // The desktop bridge decodes JSON-looking strings; other hosts can return them as-is.
            const reply = typeof result === "string" ? JSON.parse(result) as Reply : result;
            if (!reply.ok) throw new Error(reply.error);
            return reply.value;
          }
          await Tools.System.sleep(150);
        }
        throw new Error("Office operation did not return in time; read the document again before retrying.");
      } finally {
        commandInFlight = false;
      }
    });
    await controller.addJavascriptInterface("OfficeHost", {
      /** Opens the source revision before the first range read. */
      async bootstrap() {
        return { info, locale, shared: !info.saveAs, standalone: !tab, ...await storage.open() };
      },
      /** Joins the room identified by the source and revision fingerprints. */
      connect(...args: unknown[]) {
        const [key, version] = args[0] as unknown[];
        return session.connect(text(key, "document key", 64), text(version, "file version", 64));
      },
      /** Relays one collaboration frame. */
      send(...args: unknown[]) {
        const [frame] = args[0] as unknown[];
        return session.send(frame);
      },
      disconnect: session.close,
      inspectVersion: storage.inspectVersion,
      commitSave: storage.commitSave,
      acceptVersion: args => storage.acceptVersion((args as unknown[])[0]),
      readPart: args => storage.readPart((args as unknown[])[0]),
      beginSave: args => storage.beginSave((args as unknown[])[0]),
      appendSave: args => storage.appendSave((args as unknown[])[0]),
      /** Exposes the tab to chat commands after the editor mounts. */
      async editorReady() {
        if (!active) throw new Error("Office editor is closed");
        if (tab) {
          await ToolPkg.ipc.call(channel.registry, { kind: "register", info });
          if (!active) {
            await ToolPkg.ipc.call(channel.registry, { kind: "unregister", id: info.id });
            throw new Error("Office editor is closed");
          }
          registered = true;
        }
        return true;
      },
      /** Attaches each explicit selection once. */
      quote(...args: unknown[]) {
        const [value, requestId] = Array.isArray(args[0]) ? args[0] : [];
        if (!active || typeof value !== "string" || value.length > 12000 || !value.trim()) return null;
        // A bridge retry must not attach the same explicit quote twice.
        if (typeof requestId === "string") {
          if (quotedRequests.has(requestId)) return null;
          quotedRequests.add(requestId);
          if (quotedRequests.size > 128) quotedRequests.delete(quotedRequests.values().next().value!);
        }
        return { workspaceFileAction: "quote", text: value };
      },
      /** Updates the owner of the dirty indicator. */
      dirty(...args: unknown[]) {
        const [value] = args[0] as unknown[];
        if (!tab) { setDirty(value === true); return null; }
        return { workspaceFileAction: "dirty", dirty: value === true };
      },
    });
  }
  return { install, close };
}
