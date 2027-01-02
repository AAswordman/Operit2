import type { ComposeDslContext, ComposeNode } from "../../../../types/v201/compose-dsl";
import { formatOf, type DocumentInfo, type FileInput } from "./protocol";
import { editorBridge } from "./bridge";
import { storageBrowser } from "./browser";

const origin = "https://office.operit.local/";
/** Opens the storage browser or retains the editor for one selected document. */
export default function screen(ctx: ComposeDslContext): ComposeNode {
  const [tab] = ctx.useState<FileInput | null>("input", null);
  const [selected, setSelected] = ctx.useState<FileInput | null>("office-selection", null);
  const input = tab === null ? selected : tab;
  const [locale] = ctx.useState("locale", getLang());
  if (!input) return storageBrowser(ctx, locale, setSelected);
  const [dirty, setDirty] = ctx.useState("office-dirty", false);
  const [confirmClose, setConfirmClose] = ctx.useState("office-close", false);
  const [ready, setReady] = ctx.useState("office-ready", false);
  const [error, setError] = ctx.useState("office-error", "");
  const controller = ctx.createWebViewController("office");
  const assets = ctx.useRef("office-assets", new Map<string, { filePath: string; mimeType: string }>());
  const lifecycle = ctx.useRef("office-lifecycle", { stop: () => {} });

  ctx.useEffect("office-cleanup", () => () => lifecycle.current.stop(), []);

  /** Mounts the selected editor and releases its bridge when the view closes. */
  async function initialize(): Promise<void> {
    if (!input) return;
    const info: DocumentInfo = { ...input, format: formatOf(input.name), id: `office-${Date.now()}-${Math.random().toString(36).slice(2)}` };
    const bridge = editorBridge(ctx, controller, info, locale, tab !== null, setDirty);
    let active = true;
    lifecycle.current.stop = () => {
      active = false;
      assets.current.clear();
      bridge.close();
    };
    try {
      await bridge.install();
      const format = info.format;
      const resources = [
        ["", "office_html", "index.html", "text/html"],
        ["app.js", `office_${format}_js`, `${format}.js`, "application/javascript"],
        ["app.css", `office_${format}_css`, `${format}.css`, "text/css"],
      ];
      if (format === "pdf") resources.push(["pdfium.wasm", "office_pdfium", "pdfium.wasm", "application/wasm"]);
      await Promise.all(resources.map(async ([suffix, key, name, mimeType]) => {
        const filePath = await ToolPkg.readResource(key, name);
        if (active) assets.current.set(origin + suffix, { filePath, mimeType });
      }));
      if (active) setReady(true);
    } catch (failure) {
      if (!active) return;
      lifecycle.current.stop();
      setError(String(failure));
    }
  }

  const editor = ctx.UI.Box({ key: "office-editor", fillMaxSize: true, onLoad: initialize }, ready ? ctx.UI.WebView({
    key: "office", controller, url: origin, fillMaxSize: true, javaScriptEnabled: true,
    domStorageEnabled: true, supportZoom: false, useWideViewPort: true, nestedScrollInterop: false,
    onShouldOverrideUrlLoading: request => ({ action: request.url === origin ? "allow" : "cancel" }),
    onInterceptRequest: request => {
      const asset = assets.current.get(request.url);
      if (asset) return { action: "respond", response: { ...asset, statusCode: 200, reasonPhrase: "OK" } };
      return { action: /^(blob:|data:)/.test(request.url) ? "allow" : "block" };
    },
  }) : ctx.UI.Text({ text: error || ((locale.startsWith("ru") ? "Открытие документа…" : locale.startsWith("zh") ? "正在打开文档…" : "Opening document…")) }));
  if (tab) return editor;

  /** Releases this working copy before returning to its directory. */
  function close(): void {
    lifecycle.current.stop();
    setConfirmClose(false); setDirty(false); setReady(false); setError(""); setSelected(null);
  }
  const { UI, Modifier: M } = ctx;
  /** Labels standalone controls in the current host language. */
  const t = (zh: string, en: string, ru: string) => locale.startsWith("zh") ? zh : locale.startsWith("ru") ? ru : en;
  return UI.Column({ fillMaxSize: true }, [
    UI.Row({ modifier: M.padding(8, 2), verticalAlignment: "center" }, [
      UI.IconButton({ tooltip: t("返回文件列表", "Back to files", "К файлам"), onClick: () => dirty ? setConfirmClose(true) : close() }, UI.Icon({ name: "arrow_back" })),
      UI.Text({ text: t("返回文件列表", "Back to files", "К файлам"), weight: 1, style: "labelLarge" }),
    ]),
    UI.Box({ weight: 1, fillMaxWidth: true }, editor),
    ...(confirmClose ? [UI.AlertDialog({ title: t("放弃未保存的更改？", "Discard unsaved changes?", "Отменить несохранённые изменения?"),
      confirmText: t("放弃", "Discard", "Отменить"), dismissText: t("继续编辑", "Keep editing", "Продолжить"),
      onConfirm: close, onDismiss: () => setConfirmClose(false), onDismissRequest: () => setConfirmClose(false) })] : []),
  ]);
}
