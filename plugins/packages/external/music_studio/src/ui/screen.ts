import type { ComposeDslContext, ComposeNode } from "../../../../../types/v201/compose-dsl";
import { LIMITS, type Request } from "../shared/model";
const URL = "https://music.operit.local/";

/**
 * Writes rendered bytes to an explicit VFS destination without opening the save dialog.
 * Only AI-issued commands carry a destination; the interactive path keeps the native picker.
 */
async function saveToPath(destination: string, contentBase64: string): Promise<{ cancelled: false; path: string }> {
  const target = destination.trim();
  const maxBase64 = 4 * Math.ceil(64 * 1024 * 1024 / 3);
  if (!target.startsWith("/")) throw new Error("导出目的地必须是绝对路径");
  if (target.endsWith("/")) throw new Error("导出目的地必须是文件路径，不能是目录");
  if (target.split("/").some(segment => segment === "..")) throw new Error("导出目的地不能包含上级目录跳转");
  if (typeof contentBase64 !== "string" || contentBase64.length > maxBase64
    || contentBase64.length % 4 !== 0 || !/^[A-Za-z0-9+/]*={0,2}$/.test(contentBase64)) throw new Error("无效的音乐导出文件或文件超过 64 MiB");
  const directory = target.slice(0, target.lastIndexOf("/"));
  if (directory) {
    const created = await Tools.Files.mkdir(directory, true);
    if (!created.successful) throw new Error(created.details || "无法创建导出目录");
  }
  const written = await Tools.Files.writeBinary(target, contentBase64);
  if (!written.successful) throw new Error(written.details || "写入导出文件失败");
  return { cancelled: false, path: written.path || target };
}
/** Only the bundled page gets a bridge; remote navigation and resources are rejected. */
export default function screen(ctx: ComposeDslContext): ComposeNode {
  const controller = ctx.createWebViewController("music-studio");
  const themeReady = ctx.useRef("music-theme-ready", false);
  ctx.useEffect("music-theme-subscription", () => {
    const unsubscribe = ctx.Theme.subscribe(async theme => {
      if (themeReady.current) await controller.evaluateJavascript("window.MusicStudioTheme?.apply(" + JSON.stringify({ brightness: theme.brightness }) + ");");
    });
    return () => { themeReady.current = false; unsubscribe(); void controller.removeJavascriptInterface("MusicHost").catch(ctx.reportError); };
  }, []);
  const [path, setPath] = ctx.useState("music-path", ""); const [error, setError] = ctx.useState("music-error", "");
  async function initialize(): Promise<void> {
    try {
      await controller.addJavascriptInterface("MusicHost", {
        getTheme: () => { themeReady.current = true; return { brightness: ctx.Theme.getCurrent().brightness }; },
        request: async (...args: unknown[]) => { const [request] = args[0] as [Request]; return ToolPkg.ipc.call<Request, unknown>("music.service", request, { targetRuntime: "main" }); },
        pickAudio: async () => {
          const result = await ctx.openFilePicker({ picker: "document", allowMultiple: false, mimeTypes: ["audio/*"], maxContentBytes: LIMITS.audioBytes });
          if (result.cancelled) return null;
          const file = result.files[0];
          if (!file?.contentBase64 || file.size > LIMITS.audioBytes) throw Error("请选择 16 MiB 以内的音频");
          return { name: file.name || "我的采样", data: file.contentBase64 };
        },
        saveFile: async (...args: unknown[]) => {
          const [name, contentBase64, destination] = args[0] as [string, string, string | undefined];
          // An explicit destination writes straight to disk; only the interactive path opens the save dialog.
          if (typeof destination === "string" && destination.trim()) return saveToPath(destination, contentBase64);
          // 240 seconds of stereo PCM plus the effect tail fits within 64 MiB.
          const maxBase64 = 4 * Math.ceil(64 * 1024 * 1024 / 3);
          if (typeof name !== "string" || !/^[a-zA-Z0-9_-]+\.(wav|operitmusic\.json)$/.test(name)
            || typeof contentBase64 !== "string" || contentBase64.length > maxBase64
            || contentBase64.length % 4 !== 0 || !/^[A-Za-z0-9+/]*={0,2}$/.test(contentBase64)) throw new Error((russianPluginUi() ? "Неверный файл музыкального экспорта или размер больше 64 МиБ" : "无效的音乐导出文件或文件超过 64 MiB"));
          const result = await ctx.saveFile({
            suggestedName: name, contentBase64,
            mimeType: name.endsWith(".wav") ? "audio/wav" : "application/json",
            extensions: name.endsWith(".wav") ? ["wav"] : ["json"],
          });
          if (!result || typeof result.cancelled !== "boolean") throw new Error((russianPluginUi() ? "Приложение не подтвердило сохранение. Обновите программу и повторите." : "宿主未返回保存结果，请更新软件后重试"));
          if (!result.cancelled && (typeof result.path !== "string" || !result.path.trim())) throw new Error((russianPluginUi() ? "Приложение не вернуло путь. Экспорт не подтверждён." : "宿主未返回保存路径，文件导出未确认"));
          return result;
        },
      });
      setPath(await ToolPkg.readResource("music_web", "music-studio.html"));
    } catch (e) { setError(String(e)); }
  }
  return ctx.UI.Box({ fillMaxSize: true, onLoad: initialize }, path ? ctx.UI.WebView({
    key: "music-studio", controller, fillMaxSize: true, url: URL, javaScriptEnabled: true, domStorageEnabled: true,
    supportZoom: false, useWideViewPort: true, mediaPlaybackRequiresUserGesture: true,
    onPageStarted: () => { themeReady.current = false; },
    onShouldOverrideUrlLoading: r => r.url === URL ? { action: "allow" } : { action: "cancel" },
    onInterceptRequest: r => r.url === URL ? { action: "respond", response: { mimeType: "text/html", encoding: "utf-8", statusCode: 200, reasonPhrase: "OK", filePath: path } } : { action: "block" },
  }) : ctx.UI.Text({ text: error || (russianPluginUi() ? "Загрузка музыкальной студии…" : "正在加载音乐工作台…") }));
}

function russianPluginUi(): boolean { const language = (globalThis as { getLang?: () => string }).getLang; return typeof language === "function" && /^ru(?:[-_]|$)/i.test(language()); }
