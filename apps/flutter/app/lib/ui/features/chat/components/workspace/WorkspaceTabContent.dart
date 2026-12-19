// ignore_for_file: file_names

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;
import '../../../../common/markdown/StreamMarkdownRenderer.dart';

import 'package:operit2/l10n/AppLocalization.dart';
import '../../../../theme/OperitGlassSurface.dart';
import '../../viewmodel/WorkspaceFileModels.dart';
import 'browser/WorkspaceBrowserContent.dart';
import 'device/WorkspaceDeviceSurfaceContent.dart';
import 'browser/automation/WorkspaceWebVisitContent.dart';
import 'WorkspaceFileBrowserContent.dart';
import 'WorkspaceFilePreviewContent.dart';
import 'WorkspaceHomeContent.dart';
import 'WorkspaceOverviewModels.dart';
import 'WorkspaceTabModels.dart';
import 'WorkspaceArtifactOwner.dart';
import 'browser/WorkspaceBrowserViewStore.dart';
import 'terminal/WorkspaceTerminalContent.dart';
import 'terminal/WorkspaceTerminalSessions.dart';
import '../../../../main/screens/OperitScreens.dart';
import '../../../../common/contributions/PluginWorkspacePageHost.dart';

class WorkspaceTabContent extends StatelessWidget {
  const WorkspaceTabContent({
    super.key,
    required this.tab,
    this.pluginHostState = const {},
    required this.workspacePath,
    this.fileDirectory,
    required this.workspaceUsage,
    required this.terminalSessionCountListenable,
    required this.browserSessionCountListenable,
    this.terminalSessionsListenable,
    required this.onListWorkspaceFiles,
    this.onMutateWorkspaceFile,
    this.onMutateBindingDirectory,
    this.fileClipboard,
    required this.onListWorkspaceBindingDirectories,
    required this.onReadWorkspaceTextFile,
    this.onChooseFileOpener,
    this.onFileQuote,
    this.onFileDirty,
    required this.onReadWorkspaceFileBytes,
    required this.onWriteWorkspaceFileBytes,
    required this.onOpenWorkspaceFile,
    required this.onOpenFile,
    required this.onOpenFolder,
    this.onUnmountFolder,
    required this.onAddFolder,
    required this.filesListingRevision,
    this.fileChanges,
    this.onWatchWorkspaceDirectory,
    required this.onOpenTerminal,
    this.onChooseTerminal,
    this.onOpenDeviceSurface,
    this.onChooseDeviceSurface,
    this.onDeviceSurfaceTargetChanged,
    this.deviceSurfaces = const [],
    this.onSelectDeviceSurface,
    this.onCloseDeviceSurface,
    required this.onOpenTerminalSessions,
    required this.onOpenBrowserSessions,
    required this.onOpenBrowser,
    this.onSelectTerminalSession,
    this.onCloseTerminalSession,
    this.onSelectBrowserTab,
    this.onCloseBrowserSession,
    required this.onCloseCurrentTab,
    required this.onOpenWorkspaceCreator,
    required this.onBindWorkspace,
    required this.onChooseExistingWorkspace,
    required this.onUnbindWorkspace,
    required this.splitMarkdownContent,
    this.pluginHomeContent = const SizedBox.shrink(),
  });

  final WorkspaceTab tab;
  final Map<String, Object?> pluginHostState;
  final String? workspacePath;
  final String? fileDirectory;
  final WorkspaceOverviewUsage workspaceUsage;
  final ValueListenable<int> terminalSessionCountListenable;
  final ValueListenable<int> browserSessionCountListenable;
  final ValueListenable<List<WorkspaceTerminalSessionInfo>>?
  terminalSessionsListenable;
  final Future<List<WorkspaceFileEntry>> Function(String path)
  onListWorkspaceFiles;
  final WorkspaceFileMutation? onMutateWorkspaceFile;
  final WorkspaceFileMutation? onMutateBindingDirectory;
  final WorkspaceFileClipboard? fileClipboard;
  final Future<List<WorkspaceFileEntry>> Function(String path)
  onListWorkspaceBindingDirectories;
  final Future<String> Function(String path) onReadWorkspaceTextFile;
  final VoidCallback? onChooseFileOpener;
  final ValueChanged<String>? onFileQuote;
  final ValueChanged<bool>? onFileDirty;
  final Future<Uint8List> Function(String path) onReadWorkspaceFileBytes;
  final Future<void> Function(String path, Uint8List bytes)
  onWriteWorkspaceFileBytes;
  final Future<void> Function(String path) onOpenWorkspaceFile;
  final Future<void> Function(WorkspaceFileEntry entry) onOpenFile;
  final ValueChanged<WorkspaceMountedFolder> onOpenFolder;
  final ValueChanged<WorkspaceMountedFolder>? onUnmountFolder;
  final ValueChanged<WorkspaceFolderAction> onAddFolder;
  final int filesListingRevision;
  final ValueListenable<int>? fileChanges;
  final Stream<int> Function(String path)? onWatchWorkspaceDirectory;
  final VoidCallback onOpenTerminal;
  final VoidCallback? onChooseTerminal;
  final VoidCallback? onOpenDeviceSurface;
  final VoidCallback? onChooseDeviceSurface;
  final List<WorkspaceTab> deviceSurfaces;
  final void Function(String? windowId, String title)?
  onDeviceSurfaceTargetChanged;
  final ValueChanged<WorkspaceTab>? onSelectDeviceSurface;
  final ValueChanged<WorkspaceTab>? onCloseDeviceSurface;
  final VoidCallback onOpenTerminalSessions;
  final VoidCallback onOpenBrowserSessions;
  final void Function({
    WorkspaceArtifactOwner? owner,
    String? url,
    String? localFilePath,
    String? workspaceHtmlPath,
  })
  onOpenBrowser;
  final ValueChanged<WorkspaceTerminalSessionInfo>? onSelectTerminalSession;
  final ValueChanged<WorkspaceTerminalSessionInfo>? onCloseTerminalSession;
  final ValueChanged<WorkspaceBrowserTabState>? onSelectBrowserTab;
  final ValueChanged<WorkspaceBrowserTabState>? onCloseBrowserSession;
  final VoidCallback onCloseCurrentTab;
  final VoidCallback onOpenWorkspaceCreator;
  final Future<void> Function(String workspace) onBindWorkspace;
  final VoidCallback onChooseExistingWorkspace;
  final VoidCallback onUnbindWorkspace;
  final MarkdownContentSplitter splitMarkdownContent;
  final Widget pluginHomeContent;

  /// Builds the selected tab with shared workspace capability callbacks.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    switch (tab.kind) {
      case WorkspaceTabKind.home:
        return WorkspaceHomeContent(
          workspacePath: workspacePath,
          fileDirectory: fileDirectory,
          workspaceUsage: workspaceUsage,
          terminalSessionCountListenable: terminalSessionCountListenable,
          browserSessionCountListenable: browserSessionCountListenable,
          terminalSessionsListenable: terminalSessionsListenable,
          onOpenFolder: onOpenFolder,
          onUnmountFolder: onUnmountFolder,
          onAddFolder: onAddFolder,
          onCreateWorkspace: onOpenWorkspaceCreator,
          onChooseExistingWorkspace: onChooseExistingWorkspace,
          onUnbindWorkspace: onUnbindWorkspace,
          onOpenTerminal: onOpenTerminal,
          onChooseTerminal: onChooseTerminal,
          onOpenDeviceSurface: onOpenDeviceSurface,
          onChooseDeviceSurface: onChooseDeviceSurface,
          deviceSurfaces: deviceSurfaces,
          onSelectDeviceSurface: onSelectDeviceSurface,
          onCloseDeviceSurface: onCloseDeviceSurface,
          onOpenTerminalSessions: onOpenTerminalSessions,
          onOpenBrowserSessions: onOpenBrowserSessions,
          onOpenBrowser: () => onOpenBrowser(),
          onSelectTerminalSession: onSelectTerminalSession,
          onCloseTerminalSession: onCloseTerminalSession,
          onSelectBrowserTab: onSelectBrowserTab,
          onCloseBrowserSession: onCloseBrowserSession,
          pluginContent: pluginHomeContent,
        );
      case WorkspaceTabKind.workspacePicker:
        return WorkspaceFileBrowserContent(
          rootLabel: '/',
          rootRelativePath: '/',
          onListWorkspaceFiles: onListWorkspaceBindingDirectories,
          onOpenFile: onOpenFile,
          onSelectCurrentDirectory: onBindWorkspace,
          onWatchDirectory: onWatchWorkspaceDirectory,
          onMutateWorkspaceFile: onMutateBindingDirectory,
        );
      case WorkspaceTabKind.files:
        final initialRelativePath = tab.filePath?.trim() ?? '';
        final folder = workspaceUsage.mountedFolders
            .where(
              (folder) =>
                  folder.relativePath == initialRelativePath ||
                  initialRelativePath.startsWith('${folder.relativePath}/'),
            )
            .firstOrNull;
        final rootPath = (folder?.path ?? fileDirectory ?? workspacePath)
            ?.trim();
        if (rootPath == null || rootPath.isEmpty) {
          return _WorkspaceSimplePane(
            icon: Icons.folder_off_outlined,
            title: l10n.files,
            subtitle: l10n.noWorkspaceBound,
          );
        }
        final fileBrowser = WorkspaceFileBrowserContent(
          key: ValueKey<String>('files:${tab.identityToken}'),
          listingRevision: filesListingRevision,
          fileChanges: fileChanges,
          rootLabel: workspacePath ?? rootPath,
          rootRelativePath: '',
          initiallyExpandedPath: initialRelativePath,
          onListWorkspaceFiles: onListWorkspaceFiles,
          onMutateWorkspaceFile: onMutateWorkspaceFile,
          fileClipboard: fileClipboard,
          protectWorkspaceRoots: workspacePath?.trim().isNotEmpty == true,
          onOpenFile: onOpenFile,
          onOpenWorkspaceFile: onOpenWorkspaceFile,
        );
        // Match Core's managed workspace VFS root, regardless of the mount name.
        final isSyncedFolder =
            folder?.path.startsWith('/operitapp/workspaces/') == true;
        return Column(
          children: [
            if (isSyncedFolder) const _WorkspaceSyncedFolderNotice(),
            Expanded(child: fileBrowser),
          ],
        );
      case WorkspaceTabKind.terminal:
        final sessionId = tab.terminalSessionId;
        final terminalType = tab.terminalType;
        if (sessionId == null || terminalType == null) {
          return _WorkspaceSimplePane(
            icon: Icons.terminal,
            title: l10n.terminal,
            subtitle: context.l10n.uiWorkspaceTabContentSubtitle,
          );
        }
        return WorkspaceTerminalContent(
          owner: tab.owner,
          sessionId: sessionId,
          terminalType: terminalType,
          workingDir: tab.terminalWorkingDir ?? '',
        );
      case WorkspaceTabKind.browser:
        return WorkspaceBrowserContent(
          owner: tab.owner,
          sessionId: tab.browserSessionId,
          workspacePath: workspacePath,
          initialUrl: tab.url,
          initialUserAgent: tab.userAgent,
          initialHeaders: tab.headers,
          initialFilePath: tab.absolutePath,
          initialWorkspaceHtmlPath: tab.workspaceHtmlPath,
          onReadWorkspaceTextFile: onReadWorkspaceTextFile,
          onReadWorkspaceFileBytes: onReadWorkspaceFileBytes,
          onWriteWorkspaceFileBytes: onWriteWorkspaceFileBytes,
          onOpenWorkspaceFile: onOpenWorkspaceFile,
          onOpenBrowserTab: ({url, localFilePath, workspaceHtmlPath}) =>
              onOpenBrowser(
                owner: tab.owner,
                url: url,
                localFilePath: localFilePath,
                workspaceHtmlPath: workspaceHtmlPath,
              ),
          onCloseRequested: onCloseCurrentTab,
        );
      case WorkspaceTabKind.deviceSurface:
        return WorkspaceDeviceSurfaceContent(
          owner: tab.owner,
          windowId: tab.deviceWindowId,
          title: tab.title,
          onTargetChanged: onDeviceSurfaceTargetChanged,
        );
      case WorkspaceTabKind.webVisit:
        final request = tab.webVisitRequest;
        if (request == null) {
          return _WorkspaceSimplePane(
            icon: Icons.travel_explore,
            title: 'visit_web',
            subtitle: context.l10n.uiWorkspaceTabContentSubtitle2,
          );
        }
        return WorkspaceWebVisitContent(request: request);
      case WorkspaceTabKind.filePreview:
        if (tab.pluginPresentation case final presentation?) {
          return PluginWorkspacePageHost(
            key: ValueKey(presentation.identity),
            presentation: presentation,
            workspacePath: workspacePath,
            unavailable: Center(
              child: TextButton(
                onPressed: onChooseFileOpener,
                child: Text(context.l10n.workspaceOpenWith),
              ),
            ),
            onActionResult: (result) {
              if (result case {
                'workspaceFileAction': 'quote',
                'text': final String text,
              }) {
                if (text.trim().isNotEmpty && text.length <= 12000) {
                  onFileQuote?.call(text);
                }
              }
              if (result case {
                'workspaceFileAction': 'dirty',
                'dirty': final bool dirty,
              }) {
                onFileDirty?.call(dirty);
              }
            },
          );
        }
        return WorkspaceFilePreviewContent(
          tab: tab,
          onReadWorkspaceFileBytes: onReadWorkspaceFileBytes,
          onWriteWorkspaceFileBytes: onWriteWorkspaceFileBytes,
          onOpenWorkspaceFile: onOpenWorkspaceFile,
          onOpenBrowser: onOpenBrowser,
          splitMarkdownContent: splitMarkdownContent,
        );
      case WorkspaceTabKind.plugin:
        if (tab.pluginPresentation case final presentation?) {
          return PluginWorkspacePageHost(
            key: ValueKey(presentation.identity),
            presentation: presentation,
            workspacePath: workspacePath,
            hostState: pluginHostState,
          );
        }
        final packageName = tab.pluginPackageName;
        final moduleId = tab.pluginUiModuleId;
        if (packageName == null || moduleId == null) {
          return const SizedBox.shrink();
        }
        return ToolPkgComposeDslScreenRoute(
          containerPackageName: packageName,
          uiModuleId: moduleId,
          title: tab.title,
        ).build(context);
    }
  }
}

class _WorkspaceSyncedFolderNotice extends StatelessWidget {
  /// Creates a read-only notice for the synced file browser.
  const _WorkspaceSyncedFolderNotice();

  /// Places the storage guidance above the path and file tree.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final l10n = context.l10n;
    return ColoredBox(
      color: colors.secondaryContainer,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
        child: Row(
          children: [
            Icon(Icons.sync, size: 18, color: colors.onSecondaryContainer),
            const SizedBox(width: 8),
            Expanded(
              child: Text(
                l10n.workspaceMountStorageHint,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: colors.onSecondaryContainer,
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _WorkspaceSimplePane extends StatelessWidget {
  const _WorkspaceSimplePane({
    required this.icon,
    required this.title,
    required this.subtitle,
  });

  final IconData icon;
  final String title;
  final String subtitle;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(24),
        child: OperitGlassSurface(
          color: theme.colorScheme.surfaceContainerHighest.withValues(
            alpha: 0.36,
          ),
          layer: OperitGlassSurfaceLayer.card,
          borderRadius: BorderRadius.circular(18),
          border: Border.all(
            color: theme.colorScheme.outlineVariant.withValues(alpha: 0.18),
          ),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 22, vertical: 20),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: <Widget>[
                Icon(icon, size: 42, color: theme.colorScheme.primary),
                const SizedBox(height: 12),
                Text(
                  title,
                  style: theme.textTheme.titleMedium?.copyWith(
                    color: theme.colorScheme.onSurface,
                    fontWeight: OperitFontWeight.bold,
                  ),
                ),
                const SizedBox(height: 6),
                Text(
                  subtitle,
                  textAlign: TextAlign.center,
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: theme.colorScheme.onSurfaceVariant,
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
