import type { ComposeDslContext, ComposeNode } from "../../../../types/v201/compose-dsl";
import type { FileEntry } from "../../../../types/v201/results";
import { editorRoute, formatOf, maxBytes, mimeTypes, type Device, type FileInput } from "./protocol";

import { readDeviceSpace } from "./session";
import { sizeLimitError } from "./storage";

type Directory = { nodeId: string | null; label: string; path: string };

/** Builds the same node-qualified VFS address for browsing and editor sessions. */
function address(directory: Directory, path: string): string {
  return directory.nodeId === null ? path : `${directory.nodeId}:/${path}`;
}

/** Browses the selected device one directory at a time, independently of workspace bindings. */
export function storageBrowser(ctx: ComposeDslContext, locale: string, open: (file: FileInput) => void): ComposeNode {
  const { UI, Modifier: M } = ctx, colors = ctx.MaterialTheme.colorScheme;
  const [chatId] = ctx.useState<string | null>("chatId", null);
  const [dialog] = ctx.useState<{ requestId: string } | null>("presentation", null);
  const [directory, visit] = ctx.useState<Directory | null>("office-directory", null);
  const [devices, setDevices] = ctx.useState<Device[]>("office-devices", []);
  const [entries, setEntries] = ctx.useState<FileEntry[]>("office-entries", []);
  const [busy, setBusy] = ctx.useState("office-busy", false);
  const [error, setError] = ctx.useState("office-browse-error", "");
  const [refresh, reload] = ctx.useState("office-refresh", 0);
  /** Uses the language of this Office surface. */
  const t = (zh: string, en: string, ru: string) => locale.startsWith("zh") ? zh : locale.startsWith("ru") ? ru : en;
  const local = t("本机存储", "This device", "Это устройство");

  ctx.useEffect("office-list", () => {
    let active = true;
    setBusy(true); setError(""); setEntries([]); setDevices([]);
    /** Discards responses from a directory the user has already left. */
    async function load(): Promise<void> {
      if (directory === null) {
        const space = await readDeviceSpace();
        if (active) setDevices(space.nodes.filter(device => device.nodeId !== space.currentNodeId));
      } else {
        const files = directory.nodeId === null ? Tools.Files : Tools.device(directory.nodeId).Files;
        const listing = await files.list(directory.path);
        if (active) setEntries(listing.entries.filter(entry => entry.isDirectory || /\.(docx|pptx|pdf)$/i.test(entry.name))
          .sort((a, b) => Number(b.isDirectory) - Number(a.isDirectory) || a.name.localeCompare(b.name)));
      }
    }
    void load().catch(reason => { if (active) setError(String(reason)); }).finally(() => { if (active) setBusy(false); });
    return () => { active = false; };
  }, [directory, refresh]);

  /** Opens a durable file in place or exports changes to a system-picked copy. */
  async function select(path: string, size: number, saveAs: boolean): Promise<void> {
    const name = path.slice(path.lastIndexOf("/") + 1);
    formatOf(name);
    if (size > maxBytes) throw new Error(sizeLimitError(size, locale));
    const input = { path, relativePath: path, name, chatId, saveAs };
    if (!dialog) { open(input); return; }
    await ctx.navigate(editorRoute, { ...input, workspaceTabId: JSON.stringify([chatId, path]), workspaceTabTitle: name });
  }

  /** Imports one local file through the host's authorized document selector. */
  async function pick(): Promise<void> {
    setError("");
    try {
      const result = await ctx.openFilePicker({ picker: "document", allowMultiple: false, mimeTypes: Object.values(mimeTypes) });
      if (result.cancelled) return;
      const file = result.files[0];
      await select(file.path, file.size, true);
    } catch (reason) { setError(String(reason)); }
  }

  /** Displays one storage location, folder or document with an explicit action. */
  function row(key: string, icon: string, name: string, detail: string, onClick?: () => void | Promise<void>): ComposeNode {
    return UI.InkWell({ key, onClick }, UI.Row({ modifier: M.padding(18, 12), fillMaxWidth: true, spacing: 12, verticalAlignment: "center" }, [
      UI.Icon({ name: icon, tint: onClick ? colors.primary : colors.outline, size: 22 }),
      UI.Column({ weight: 1, horizontalAlignment: "start" }, [
        UI.Text({ text: name, style: "bodyMedium", maxLines: 2, overflow: "ellipsis", color: onClick ? colors.onSurface : colors.outline }),
        ...(detail ? [UI.Text({ text: detail, style: "bodySmall", color: colors.onSurfaceVariant })] : []),
      ]),
      ...(onClick ? [UI.Icon({ name: "chevron_right", tint: colors.outline, size: 18 })] : []),
    ]));
  }

  /** Returns to the parent on the same device, or to the device list from its root. */
  function back(): void {
    if (!directory || directory.path === "/") visit(null);
    else visit({ ...directory, path: directory.path.slice(0, Math.max(1, directory.path.lastIndexOf("/"))) });
  }

  const rows: ComposeNode[] = [];
  if (!directory) {
    rows.push(row("local", "storage", local, "", () => visit({ nodeId: null, label: local, path: "/" })),
      row("pick", "file_open", t("从系统选择文件", "Choose a file", "Выбрать файл"), t("编辑后另存为", "Save changes as a copy", "Сохранение в новый файл"), pick));
    for (const device of [...devices].sort((a, b) => Number(b.reachable) - Number(a.reachable))) {
      const label = device.userName ? `${device.userName} · ${device.displayName}` : device.displayName;
      rows.push(row(device.nodeId, "devices", label, device.reachable ? t("远程存储", "Remote storage", "Удалённое хранилище") : t("离线", "Offline", "Не в сети"),
        device.reachable ? () => visit({ nodeId: device.nodeId, label, path: "/" }) : undefined));
    }
  } else {
    const icons = { docx: "description_outlined", pptx: "slideshow", pdf: "picture_as_pdf" };
    for (const entry of entries) {
      const path = directory.path === "/" ? `/${entry.name}` : `${directory.path}/${entry.name}`;
      rows.push(entry.isDirectory ? row(path, "folder_outlined", entry.name, "", () => visit({ ...directory, path }))
        : row(path, icons[formatOf(entry.name)], entry.name, `${formatOf(entry.name).toUpperCase()}  ·  ${entry.size < 1048576 ? `${Math.ceil(entry.size / 1024)} KiB` : `${(entry.size / 1048576).toFixed(1)} MiB`}`, () => select(address(directory, path), entry.size, false).catch(reason => setError(String(reason)))));
    }
    if (!entries.length && !busy && !error) rows.push(UI.Text({ modifier: M.padding(16), text: t("没有文件夹或支持的文档", "No folders or supported documents", "Нет папок или поддерживаемых документов") }));
  }
  return UI.Column({ key: "office-browser", fillMaxSize: true }, [
    UI.Row({ modifier: M.padding(8), verticalAlignment: "center", spacing: 4 }, [
      ...(directory ? [UI.IconButton({ tooltip: t("上一级", "Up", "Вверх"), onClick: back }, UI.Icon({ name: "arrow_back" }))] : []),
      UI.Column({ weight: 1, horizontalAlignment: "start" }, [
        UI.Text({ text: directory ? directory.label : t("打开文档", "Open document", "Открыть документ"), style: "titleMedium" }),
        UI.Text({ text: directory ? directory.path : "DOCX · PPTX · PDF", style: "bodySmall", maxLines: 2, overflow: "ellipsis", color: colors.onSurfaceVariant }),
      ]),
      UI.IconButton({ tooltip: t("刷新", "Refresh", "Обновить"), onClick: () => reload(refresh + 1) }, UI.Icon({ name: "refresh" })),
      ...(dialog ? [UI.IconButton({ tooltip: t("关闭", "Close", "Закрыть"), onClick: () => ({ type: "toolpkg.presentation.cancel", requestId: dialog.requestId }) }, UI.Icon({ name: "close" }))] : []),
    ]),
    busy ? UI.LinearProgressIndicator({ fillMaxWidth: true }) : UI.Divider({ height: 1 }),
    ...(error ? [UI.Text({ text: error, color: colors.error, modifier: M.padding(12) })] : []),
    UI.LazyColumn({ key: directory ? address(directory, directory.path) : "devices", weight: 1, fillMaxWidth: true }, rows),
  ]);
}
