import type { ComposeDslContext, ComposeNode } from "../../../../types/v201/compose-dsl";

const origin = "https://html-cards.operit.local/";

export default function HtmlCard(ctx: ComposeDslContext): ComposeNode {
  const [xml] = ctx.useState("xmlContent", "");
  const [height, setHeight] = ctx.useState("cardHeight", 72);
  const [ready, setReady] = ctx.useState("ready", false);
  const [error, setError] = ctx.useState("error", "");
  const controller = ctx.createWebViewController("card");
  const assets = ctx.useRef("assets", new Map<string, { filePath: string; mimeType: string }>());
  const loaded = ctx.useRef("loaded", false);
  const color = ctx.Theme.getCurrent().colors.onSurface;
  const input = ctx.useRef("input", "");
  input.current = JSON.stringify([xml, color]);

  async function initialize(): Promise<void> {
    try {
      for (const [path, key, mimeType] of [["", "card", "text/html"], ["symbols.woff2", "symbols", "font/woff2"]]) {
        assets.current.set(origin + path, { filePath: await ToolPkg.readResource(key, path || "index.html"), mimeType });
      }
      await controller.addJavascriptInterface("CardSize", {
        resize: (args: unknown) => {
          const value = Array.isArray(args) ? args[0] : undefined;
          if (typeof value === "number" && Number.isFinite(value)) setHeight(Math.max(1, Math.min(1200, Math.ceil(value))));
        },
      });
      setReady(true);
    } catch (failure) {
      setError(String(failure));
    }
  }

  // Keep a single document while the XML stream and the host theme change.
  async function publish(): Promise<void> {
    if (loaded.current) await controller.evaluateJavascript("window.renderCard(..." + input.current + ")");
  }
  ctx.useEffect("content", () => {
    void publish().catch(ctx.reportError);
    return () => {};
  }, [xml, color]);

  return ctx.UI.Box({ fillMaxWidth: true, onLoad: initialize }, ready ? ctx.UI.WebView({
    controller, url: origin, fillMaxWidth: true, height, javaScriptEnabled: true,
    supportZoom: false, domStorageEnabled: false, allowFileAccess: false, allowContentAccess: false,
    onPageFinished: async () => { loaded.current = true; await publish(); },
    onShouldOverrideUrlLoading: request => ({ action: request.url === origin ? "allow" : "cancel" }),
    onInterceptRequest: request => {
      const asset = assets.current.get(request.url);
      if (!asset) return { action: "block" };
      return { action: "respond", response: { ...asset, encoding: "utf-8", statusCode: 200, reasonPhrase: "OK" } };
    },
  }) : ctx.UI.Text({ text: error }));
}
