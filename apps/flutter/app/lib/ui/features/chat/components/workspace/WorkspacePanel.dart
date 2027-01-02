// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:operit_folder_access/operit_folder_access.dart';
import 'package:operit_ui/operit_ui.dart' show ThemeSurfaceRegion;
import 'package:operit2/core/browser/BrowserSessions.dart';
import 'package:operit2/core/bridge/ProxyCoreRuntimeBridge.dart';
import 'package:operit2/core/host/AppToastController.dart';
import 'package:operit2/core/host/browser/RuntimeBrowserSessionRegistry.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart'
    as core_proxy;
import 'package:operit2/core/web_visit/WebVisitModels.dart';
import '../../../../common/components/RetainedPage.dart';
import '../../../../common/TerminalLabels.dart';
import '../../../../common/contributions/ToolPkgChatUiCatalog.dart';
import '../../../../common/contributions/EmbeddedPluginSurfaceCatalog.dart';
import '../../../../common/contributions/EmbeddedPluginSurfaceHost.dart';
import '../../../../common/contributions/PluginWorkspacePresentation.dart';
import '../../../../main/layout/SidebarDockController.dart';
import '../../../../main/navigation/ToolPkgCatalogChangeBus.dart';
import '../../../../main/components/DrawerContentDialogs.dart';

import 'package:operit2/l10n/AppLocalization.dart';
import '../../../../theme/OperitTheme.dart';
import 'WorkspacePanelSurface.dart';
import 'file_preview/WorkspaceTextDocument.dart';
import '../../viewmodel/WorkspaceFileModels.dart';
import 'WorkspaceOverviewModels.dart';
import 'WorkspaceOverviewContributionCatalog.dart';
import 'WorkspaceTabContent.dart';
import 'WorkspaceTabModels.dart';
import 'WorkspaceFileOpener.dart';
import 'WorkspaceFileAccess.dart';
import 'WorkspaceArtifactOwner.dart';
import 'WorkspaceArtifactPicker.dart';
import 'WorkspaceDeviceSessionPicker.dart';
import 'device/WorkspaceDeviceSurfacePicker.dart';
import 'WorkspaceSession.dart';
import 'WorkspaceUnbindDialog.dart';
import 'WorkspaceCreateDialog.dart';
import 'WorkspaceTabStrip.dart';
import 'WorkspaceTopBarButton.dart';
import 'browser/WorkspaceBrowserViewStore.dart';
import 'package:operit2/core/web_visit/RuntimeWebVisitRegistry.dart';
import 'file_preview/WorkspaceTextCloseDialog.dart';
import 'terminal/WorkspaceTerminalSessions.dart';
import 'terminal/WorkspaceTerminalLaunch.dart';

class WorkspacePanel extends StatefulWidget {
  const WorkspacePanel({
    super.key,
    this.sidebarDockController,
    required this.session,
    required this.currentChatId,
    required this.hasBoundWorkspace,
    required this.workspacePath,
    this.fileDirectory,
    required this.chatCore,
    required this.onListWorkspaceFiles,
    this.onMutateWorkspaceFile,
    required this.onListWorkspaceBindingDirectories,
    required this.onReadWorkspaceTextFile,
    required this.onReadWorkspaceFileBytes,
    required this.onWriteWorkspaceFileBytes,
    required this.onOpenWorkspaceFile,
    required this.onUnbindWorkspace,
    this.onFileQuote,
    this.onCloseWorkspace,
  });

  final WorkspaceSession session;
  final String? currentChatId;
  final SidebarDockController? sidebarDockController;
  final bool hasBoundWorkspace;
  final String? workspacePath;
  final String? fileDirectory;
  final GeneratedChatRuntimeHolderMainCoreProxy chatCore;
  final Future<List<WorkspaceFileEntry>> Function(String path)
  onListWorkspaceFiles;
  final WorkspaceFileMutation? onMutateWorkspaceFile;
  final Future<List<WorkspaceFileEntry>> Function(String path)
  onListWorkspaceBindingDirectories;
  final Future<String> Function(String path) onReadWorkspaceTextFile;
  final Future<Uint8List> Function(String path) onReadWorkspaceFileBytes;
  final Future<void> Function(String path, Uint8List bytes)
  onWriteWorkspaceFileBytes;
  final Future<void> Function(String path) onOpenWorkspaceFile;
  final Future<void> Function() onUnbindWorkspace;
  final void Function(String fileName, String text)? onFileQuote;
  final VoidCallback? onCloseWorkspace;

  @override
  State<WorkspacePanel> createState() => _WorkspacePanelState();
}

class _WorkspacePanelState extends State<WorkspacePanel> {
  static final GeneratedCoreProxyClients _coreClients =
      GeneratedCoreProxyClients(ProxyCoreRuntimeBridge());
  final RuntimeBrowserSessionRegistry _browserSessionRegistry =
      RuntimeBrowserSessionRegistry.instance;
  final WorkspaceBrowserViewStore _browserViewStore =
      WorkspaceBrowserViewStore.instance;
  final RuntimeWebVisitRegistry _webVisitSessionRegistry =
      RuntimeWebVisitRegistry.instance;
  final WorkspaceTerminalSessions _terminalSessions =
      const WorkspaceTerminalSessions();

  /// Returns the workspace state owned by the main chat shell.
  WorkspaceSession get _session => widget.session;
  final GlobalKey _primaryPaneKey = GlobalKey();
  final GlobalKey _secondaryPaneKey = GlobalKey();
  int? _dropHoverPaneIndex;
  _WorkspaceDropZone? _dropHoverZone;
  final _fileChanges = ValueNotifier<int>(0);
  final _folderFileWatches = <String, StreamSubscription<int>>{};
  StreamSubscription<List<WorkspaceFileEntry>>? _workspaceFoldersSubscription;
  StreamSubscription<int>? _materializedFilesSubscription;
  int _fileWatchGeneration = 0;
  bool _fileChangeScheduled = false;
  bool _documentsChanged = false;
  bool _refreshingDocuments = false;
  int _filesListingRevision = 0;
  late final _fileClipboard = WorkspaceFileClipboard(
    publishFile: (path, cut) => _coreClients.application
        .workspaceService()
        .copyWorkspaceFileToClipboard(
          chatId: widget.currentChatId!,
          relativePath: path,
          cut: cut,
        ),
    importFiles: (directory, paths, cut) =>
        _coreClients.application.workspaceService().pasteWorkspaceFiles(
          chatId: widget.currentChatId!,
          relativePath: directory,
          paths: paths,
          cut: cut,
        ),
  );
  bool _workspaceUnbindDialogOpen = false;
  final Map<(String, String), WorkspaceTerminalSessionInfo>
  _remoteTerminalEntries = {};
  List<WorkspaceTerminalSessionInfo> _terminalSessionEntries =
      const <WorkspaceTerminalSessionInfo>[];
  final ValueNotifier<List<WorkspaceTerminalSessionInfo>>
  _terminalSessionsNotifier = ValueNotifier<List<WorkspaceTerminalSessionInfo>>(
    const <WorkspaceTerminalSessionInfo>[],
  );
  final ValueNotifier<int> _terminalSessionCount = ValueNotifier<int>(0);
  final ValueNotifier<int> _browserSessionCount = ValueNotifier<int>(0);
  final Set<String> _attachingBrowserSessions = <String>{};
  List<core_proxy.ChatHistoryListItem>? _workspaceOverviewHistories;
  ({Object error, StackTrace stackTrace})? _workspaceOverviewHistoryError;
  WorkspaceOverviewChatScope? _workspaceOverviewChatScope;
  bool? _workspaceOverviewUseEnglish;
  final WorkspaceOverviewContributionCatalog _workspaceOverviewContributions =
      WorkspaceOverviewContributionCatalog();
  final EmbeddedPluginSurfaceCatalog _embeddedContributions =
      EmbeddedPluginSurfaceCatalog(
        clients: _coreClients,
        surfaces: const {'workspace_home'},
      );
  List<WorkspaceFileEntry> _workspaceOverviewMountedFolders =
      const <WorkspaceFileEntry>[];
  bool _workspaceOverviewMountedFoldersLoading = false;
  String? _workspaceOverviewMountedFoldersError;
  int _workspaceOverviewMountedFoldersLoadGeneration = 0;
  int _workspaceOverviewHistoryWatchGeneration = 0;
  StreamSubscription<List<WorkspaceTerminalSessionInfo>>?
  _terminalSessionSubscription;
  StreamSubscription<List<core_proxy.ChatHistoryListItem>>?
  _workspaceOverviewHistorySubscription;
  StreamSubscription<void>? _workspaceOverviewCatalogSubscription;

  /// Subscribes the mounted panel to workspace histories and catalog changes.
  @override
  void initState() {
    super.initState();
    _watchWorkspaceFiles();
    _materializedFilesSubscription = _coreClients.application
        .workspaceService()
        .materializedFilesRevisionFlow()
        .skip(1)
        .listen(
          (_) => _scheduleFileChange(),
          onError: (Object error, StackTrace stack) =>
              debugPrint('Workspace materialization watch failed: $error'),
        );
    _session.addListener(_handleSessionChanged);
    widget.sidebarDockController?.addListener(_handleSidebarDockChanged);
    _syncDockedPluginTabs();
    unawaited(
      _browserViewStore.ensureLoaded().catchError((
        Object error,
        StackTrace stackTrace,
      ) {
        debugPrint('Failed to load browser sessions: $error\n$stackTrace');
      }),
    );
    _browserSessionRegistry.addListener(_handleBrowserSessionRegistryChanged);
    _handleBrowserSessionRegistryChanged();
    _browserViewStore.addListener(_handleBrowserViewStoreChanged);
    WorkspaceBrowserViewStore.sessionChanges.addListener(
      _handleBrowserViewStoreChanged,
    );
    _registerWebVisitControls();
    _workspaceOverviewContributions.addListener(
      _handleWorkspaceOverviewContributionsChanged,
    );
    _workspaceOverviewCatalogSubscription = ToolPkgCatalogChangeBus.listen(
      _refreshWorkspaceOverviewContributions,
    );
    _watchWorkspaceOverviewHistories();
    unawaited(_refreshWorkspaceOverviewMountedFolders());
    unawaited(_refreshTerminalSessionEntries());
    _terminalSessionSubscription = _terminalSessions.watchSessions().listen(
      (sessions) {
        if (!mounted) {
          return;
        }
        _updateTerminalSessionEntries(sessions);
      },
      onError: (Object error, StackTrace stackTrace) {
        debugPrint('Failed to watch terminal sessions: $error\n$stackTrace');
      },
    );
    _consumePendingTerminalOpen(deferToPostFrame: true);
  }

  /// Reloads localized catalog display data when the host language changes.
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _embeddedContributions.setLanguage(
      Localizations.localeOf(context).languageCode,
    );
    final useEnglish = Localizations.localeOf(context).languageCode == 'en';
    if (_workspaceOverviewUseEnglish != useEnglish) {
      _workspaceOverviewUseEnglish = useEnglish;
      _refreshWorkspaceOverviewContributions();
    }
  }

  /// Rebinds subscriptions and projections when the actual chat or workspace changes.
  @override
  void didUpdateWidget(covariant WorkspacePanel oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.currentChatId != widget.currentChatId ||
        oldWidget.workspacePath != widget.workspacePath ||
        oldWidget.fileDirectory != widget.fileDirectory) {
      _fileClipboard.value = null;
      _filesListingRevision++;
      _watchWorkspaceFiles();
    }
    if (oldWidget.sidebarDockController != widget.sidebarDockController) {
      oldWidget.sidebarDockController?.removeListener(
        _handleSidebarDockChanged,
      );
      widget.sidebarDockController?.addListener(_handleSidebarDockChanged);
      _syncDockedPluginTabs();
    }
    _registerWebVisitControls();
    if (oldWidget.chatCore != widget.chatCore) {
      _watchWorkspaceOverviewHistories();
    }
    final workspaceBindingChanged =
        oldWidget.currentChatId != widget.currentChatId ||
        oldWidget.hasBoundWorkspace != widget.hasBoundWorkspace ||
        oldWidget.workspacePath != widget.workspacePath;
    if (workspaceBindingChanged) {
      _refreshWorkspaceOverviewContributions();
      unawaited(_refreshWorkspaceOverviewMountedFolders());
    }
    if (!oldWidget.hasBoundWorkspace && widget.hasBoundWorkspace) {
      _replacePickerTabWithFilesTab();
    }
  }

  /// Releases subscriptions and invalidates every asynchronous overview request.
  @override
  void dispose() {
    _fileWatchGeneration++;
    unawaited(_workspaceFoldersSubscription?.cancel());
    unawaited(_materializedFilesSubscription?.cancel());
    for (final subscription in _folderFileWatches.values) {
      unawaited(subscription.cancel());
    }
    _folderFileWatches.clear();
    _fileChanges.dispose();
    _fileClipboard.dispose();
    _embeddedContributions.dispose();
    _session.removeListener(_handleSessionChanged);
    widget.sidebarDockController?.removeListener(_handleSidebarDockChanged);
    _webVisitSessionRegistry.clearControls(this);
    _browserSessionRegistry.removeListener(
      _handleBrowserSessionRegistryChanged,
    );
    _browserViewStore.removeListener(_handleBrowserViewStoreChanged);
    WorkspaceBrowserViewStore.sessionChanges.removeListener(
      _handleBrowserViewStoreChanged,
    );
    ++_workspaceOverviewHistoryWatchGeneration;
    ++_workspaceOverviewMountedFoldersLoadGeneration;
    unawaited(_workspaceOverviewHistorySubscription?.cancel());
    unawaited(_workspaceOverviewCatalogSubscription?.cancel());
    _workspaceOverviewContributions.removeListener(
      _handleWorkspaceOverviewContributionsChanged,
    );
    _workspaceOverviewContributions.dispose();
    unawaited(_terminalSessionSubscription?.cancel());
    _terminalSessionCount.dispose();
    _terminalSessionsNotifier.dispose();
    _browserSessionCount.dispose();
    super.dispose();
  }

  /// Rebuilds after a turn review selects the workspace diff tab.
  void _handleSessionChanged() {
    if (!mounted) {
      return;
    }
    _consumePendingTerminalOpen(deferToPostFrame: false);
    setState(() {});
  }

  void _consumePendingTerminalOpen({required bool deferToPostFrame}) {
    if (!_session.pendingTerminalOpen) {
      return;
    }
    _session.pendingTerminalOpen = false;
    if (deferToPostFrame) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) {
          return;
        }
        unawaited(_createAndOpenTerminalSession());
      });
      return;
    }
    unawaited(_createAndOpenTerminalSession());
  }

  /// Refreshes peer plugin tabs after a sidebar dock movement.
  void _handleSidebarDockChanged() {
    if (!mounted) {
      return;
    }
    setState(_syncDockedPluginTabs);
  }

  /// Projects globally docked plugins into every workspace's local tab list.
  void _syncDockedPluginTabs() {
    final controller = widget.sidebarDockController;
    if (controller == null) {
      return;
    }
    final dockedById = <String, SidebarDockedPluginView>{
      for (final view in controller.secondaryViews) view.entry.entryId: view,
    };
    _session.tabs.removeWhere(
      (tab) =>
          tab.kind == WorkspaceTabKind.plugin &&
          tab.pluginPresentation == null &&
          !dockedById.containsKey(tab.pluginEntryId),
    );
    _session.secondaryTabs.removeWhere(
      (tab) =>
          tab.kind == WorkspaceTabKind.plugin &&
          tab.pluginPresentation == null &&
          !dockedById.containsKey(tab.pluginEntryId),
    );
    final existingIds = <String>{
      for (final tab in <WorkspaceTab>[
        ..._session.tabs,
        ..._session.secondaryTabs,
      ])
        if (tab.kind == WorkspaceTabKind.plugin && tab.pluginEntryId != null)
          tab.pluginEntryId!,
    };
    String? addedPluginEntryId;
    for (final view in controller.secondaryViews) {
      if (existingIds.contains(view.entry.entryId)) {
        continue;
      }
      _session.tabs.add(
        WorkspaceTab(
          kind: WorkspaceTabKind.plugin,
          title: view.entry.title,
          icon: view.entry.icon,
          closable: false,
          pluginEntryId: view.entry.entryId,
          pluginPackageName: view.route.ownerPackageName,
          pluginUiModuleId: view.route.toolPkgUiModuleId,
        ),
      );
      addedPluginEntryId = view.entry.entryId;
    }
    _session.selectedIndex = _clampSelectedIndex(
      _session.selectedIndex,
      _session.tabs,
    );
    _session.secondarySelectedIndex = _clampSelectedIndex(
      _session.secondarySelectedIndex,
      _session.secondaryTabs,
    );
    if (addedPluginEntryId != null) {
      _session.selectedIndex = _session.tabs.indexWhere(
        (tab) => tab.pluginEntryId == addedPluginEntryId,
      );
    }
    _collapseEmptyPane();
  }

  @override
  Widget build(BuildContext context) {
    final snapshot = OperitTheme.of(context).themePreferenceSnapshot;
    return WorkspacePanelSurface(
      surfaceStyle: snapshot.surfaceStyleFor(ThemeSurfaceRegion.panel),
      child: _buildWorkspaceLayout(),
    );
  }

  /// Builds the workspace layout with one or two independently tabbed panes.
  Widget _buildWorkspaceLayout() {
    if (_session.splitAxis == null) {
      return _buildWorkspacePane(0);
    }
    final firstPane = _session.secondaryPaneFirst ? 1 : 0;
    final secondPane = _session.secondaryPaneFirst ? 0 : 1;
    final first = Expanded(
      flex: (_session.splitRatio * 1000).round().clamp(200, 800),
      child: _buildWorkspacePane(firstPane),
    );
    final second = Expanded(
      flex: ((1 - _session.splitRatio) * 1000).round().clamp(200, 800),
      child: _buildWorkspacePane(secondPane),
    );
    return LayoutBuilder(
      builder: (context, constraints) {
        final extent = _session.splitAxis == WorkspaceSplitAxis.vertical
            ? constraints.maxWidth
            : constraints.maxHeight;
        final divider = _WorkspacePaneDivider(
          axis: _session.splitAxis!,
          extent: extent,
          onDelta: (delta, totalExtent) {
            if (totalExtent <= 0) {
              return;
            }
            setState(() {
              final change = delta / totalExtent;
              _session.splitRatio = (_session.splitRatio + change).clamp(
                0.2,
                0.8,
              );
            });
          },
        );
        return _session.splitAxis == WorkspaceSplitAxis.vertical
            ? Row(children: <Widget>[first, divider, second])
            : Column(children: <Widget>[first, divider, second]);
      },
    );
  }

  /// Builds one pane, including its tab strip, content stack, and drop zones.
  Widget _buildWorkspacePane(int paneIndex) {
    final paneTabs = _tabsForPane(paneIndex);
    final selectedIndex = _selectedIndexForPane(paneIndex);
    final closeWorkspace = paneIndex == 0 ? widget.onCloseWorkspace : null;
    final tabs = WorkspaceTabStrip(
      tabs: paneTabs,
      selectedIndex: selectedIndex,
      onSelected: (index) => _selectTab(index, paneIndex: paneIndex),
      onClosed: (index) => _closeTab(index, paneIndex: paneIndex),
      onCloseTabs: _closeTabs,
      onOpenWith: _chooseFileOpener,
    );
    final content = Column(
      children: <Widget>[
        if (closeWorkspace == null)
          tabs
        else
          Row(
            children: [
              Expanded(child: tabs),
              WorkspaceTopBarButton(
                open: true,
                hasBoundWorkspace: widget.hasBoundWorkspace,
                onPressed: closeWorkspace,
              ),
            ],
          ),
        Expanded(
          child: IndexedStack(
            index: selectedIndex,
            children: <Widget>[
              for (final (tabIndex, tab) in paneTabs.indexed)
                KeyedSubtree(
                  key: ValueKey<String>('pane-$paneIndex-${_tabIdentity(tab)}'),
                  child: RetainedPage(
                    active: tabIndex == selectedIndex,
                    child: Builder(
                      builder: (_) =>
                          _buildTabContent(tab, paneIndex: paneIndex),
                    ),
                  ),
                ),
            ],
          ),
        ),
      ],
    );
    final paneKey = paneIndex == 0 ? _primaryPaneKey : _secondaryPaneKey;
    return SizedBox.expand(
      key: paneKey,
      child: DragTarget<Object>(
        onWillAcceptWithDetails: (details) =>
            _canAcceptWorkspaceDrop(details.data),
        onMove: (details) {
          final zone = _dropZoneForGlobalOffset(
            paneKey.currentContext!,
            details.offset,
          );
          if (_dropHoverPaneIndex == paneIndex && _dropHoverZone == zone) {
            return;
          }
          setState(() {
            _dropHoverPaneIndex = paneIndex;
            _dropHoverZone = zone;
          });
        },
        onLeave: (data) {
          if (_dropHoverPaneIndex != paneIndex) {
            return;
          }
          setState(() {
            _dropHoverPaneIndex = null;
            _dropHoverZone = null;
          });
        },
        onAcceptWithDetails: (details) {
          final zone = _dropZoneForGlobalOffset(
            paneKey.currentContext!,
            details.offset,
          );
          _clearDropHover();
          _acceptWorkspaceDrop(details.data, paneIndex: paneIndex, zone: zone);
        },
        builder: (context, candidateData, rejectedData) {
          final zone = _dropHoverPaneIndex == paneIndex ? _dropHoverZone : null;
          return Stack(
            fit: StackFit.expand,
            children: <Widget>[
              content,
              if (candidateData.isNotEmpty && zone != null)
                _buildDropOverlay(context, zone),
            ],
          );
        },
      ),
    );
  }

  /// Returns whether a plugin or regular tab can enter a workspace pane.
  bool _canAcceptWorkspaceDrop(Object data) {
    if (data is SidebarDockDragPayload) {
      final controller = widget.sidebarDockController;
      return controller != null &&
          controller.canMove(data.entryId, SidebarDockLocation.secondary);
    }
    if (data is WorkspaceTabDragPayload) {
      return _containsWorkspaceTab(data.tab);
    }
    return false;
  }

  /// Returns whether a dragged regular tab is currently present in a pane.
  bool _containsWorkspaceTab(WorkspaceTab tab) {
    return _session.tabs.contains(tab) || _session.secondaryTabs.contains(tab);
  }

  /// Returns the mutable tab list belonging to a physical pane index.
  List<WorkspaceTab> _tabsForPane(int paneIndex) {
    return paneIndex == 1 ? _session.secondaryTabs : _session.tabs;
  }

  /// Returns the selected tab index belonging to a physical pane index.
  int _selectedIndexForPane(int paneIndex) {
    final tabs = _tabsForPane(paneIndex);
    final value = identical(tabs, _session.tabs)
        ? _session.selectedIndex
        : _session.secondarySelectedIndex;
    return _clampSelectedIndex(value, tabs);
  }

  /// Keeps one selected index valid for a mutable workspace tab list.
  int _clampSelectedIndex(int value, List<WorkspaceTab> tabs) {
    if (tabs.isEmpty) {
      return 0;
    }
    return value.clamp(0, tabs.length - 1).toInt();
  }

  /// Converts a global drag position into one of the five pane drop zones.
  _WorkspaceDropZone _dropZoneForGlobalOffset(
    BuildContext paneContext,
    Offset globalOffset,
  ) {
    // Existing splits accept tabs into the hovered group without splitting it.
    if (_session.splitAxis != null) {
      return _WorkspaceDropZone.center;
    }
    final renderObject = paneContext.findRenderObject()! as RenderBox;
    final local = renderObject.globalToLocal(globalOffset);
    final size = renderObject.size;
    if (local.dx <= size.width * 0.25) {
      return _WorkspaceDropZone.left;
    }
    if (local.dx >= size.width * 0.75) {
      return _WorkspaceDropZone.right;
    }
    if (local.dy <= size.height * 0.25) {
      return _WorkspaceDropZone.top;
    }
    if (local.dy >= size.height * 0.75) {
      return _WorkspaceDropZone.bottom;
    }
    return _WorkspaceDropZone.center;
  }

  /// Builds the visible highlight for the currently hovered drop zone.
  Widget _buildDropOverlay(BuildContext context, _WorkspaceDropZone zone) {
    final color = Theme.of(context).colorScheme.primary;
    final decoration = BoxDecoration(
      color: color.withValues(alpha: 0.14),
      border: Border.all(color: color, width: 2),
    );
    if (zone == _WorkspaceDropZone.center) {
      return IgnorePointer(child: DecoratedBox(decoration: decoration));
    }
    final horizontal =
        zone == _WorkspaceDropZone.left || zone == _WorkspaceDropZone.right;
    final alignment = switch (zone) {
      _WorkspaceDropZone.left => Alignment.centerLeft,
      _WorkspaceDropZone.right => Alignment.centerRight,
      _WorkspaceDropZone.top => Alignment.topCenter,
      _WorkspaceDropZone.bottom => Alignment.bottomCenter,
      _WorkspaceDropZone.center => Alignment.center,
    };
    return IgnorePointer(
      child: Align(
        alignment: alignment,
        child: FractionallySizedBox(
          widthFactor: horizontal ? 0.5 : 1,
          heightFactor: horizontal ? 1 : 0.5,
          child: DecoratedBox(decoration: decoration),
        ),
      ),
    );
  }

  /// Clears any active workspace drop-zone highlight.
  void _clearDropHover() {
    if (_dropHoverPaneIndex == null && _dropHoverZone == null) {
      return;
    }
    setState(() {
      _dropHoverPaneIndex = null;
      _dropHoverZone = null;
    });
  }

  /// Accepts a plugin or regular tab drop into a pane or directional split.
  void _acceptWorkspaceDrop(
    Object data, {
    required int paneIndex,
    required _WorkspaceDropZone zone,
  }) {
    if (data is WorkspaceTabDragPayload) {
      _moveWorkspaceTabToPane(data.tab, paneIndex: paneIndex, zone: zone);
      return;
    }
    if (data is! SidebarDockDragPayload) {
      return;
    }
    _acceptPluginDrop(data, paneIndex: paneIndex, zone: zone);
  }

  /// Accepts a plugin drop into a pane or creates a directional split.
  void _acceptPluginDrop(
    SidebarDockDragPayload payload, {
    required int paneIndex,
    required _WorkspaceDropZone zone,
  }) {
    final controller = widget.sidebarDockController;
    if (controller == null ||
        !controller.canMove(payload.entryId, SidebarDockLocation.secondary)) {
      return;
    }
    final alreadySecondary = controller.secondaryViews.any(
      (view) => view.entry.entryId == payload.entryId,
    );
    if (!alreadySecondary) {
      controller.move(
        payload.entryId,
        location: SidebarDockLocation.secondary,
        insertionIndex: controller.secondaryViews.length,
      );
    }
    final view = controller.secondaryViews.firstWhere(
      (item) => item.entry.entryId == payload.entryId,
    );
    final pluginTab = WorkspaceTab(
      kind: WorkspaceTabKind.plugin,
      title: view.entry.title,
      icon: view.entry.icon,
      closable: false,
      pluginEntryId: view.entry.entryId,
      pluginPackageName: view.route.ownerPackageName,
      pluginUiModuleId: view.route.toolPkgUiModuleId,
    );
    setState(() {
      _removePluginFromPanes(payload.entryId);
      if (_session.splitAxis == null && zone != _WorkspaceDropZone.center) {
        _session.splitAxis =
            zone == _WorkspaceDropZone.left || zone == _WorkspaceDropZone.right
            ? WorkspaceSplitAxis.vertical
            : WorkspaceSplitAxis.horizontal;
        _session.secondaryPaneFirst =
            zone == _WorkspaceDropZone.left || zone == _WorkspaceDropZone.top;
        _session.secondaryTabs.add(pluginTab);
        _session.secondarySelectedIndex = 0;
        _session.splitRatio = 0.5;
        return;
      }
      final targetTabs = _tabsForPane(paneIndex);
      final targetIndex = targetTabs.indexWhere(
        (tab) => tab.pluginEntryId == payload.entryId,
      );
      if (targetIndex >= 0) {
        targetTabs[targetIndex] = pluginTab;
        _setSelectedIndexForPane(paneIndex, targetIndex);
      } else {
        targetTabs.add(pluginTab);
        _setSelectedIndexForPane(paneIndex, targetTabs.length - 1);
      }
      _collapseEmptyPane();
    });
  }

  /// Removes an empty secondary group after a completed tab mutation.
  void _collapseEmptyPane() {
    if (_session.secondaryTabs.isNotEmpty) {
      return;
    }
    _session.splitAxis = null;
    _session.secondaryPaneFirst = false;
    _session.splitRatio = 0.5;
    _session.secondarySelectedIndex = 0;
    _dropHoverPaneIndex = null;
    _dropHoverZone = null;
  }

  /// Moves a regular workspace tab into a pane or creates a directional split.
  void _moveWorkspaceTabToPane(
    WorkspaceTab tab, {
    required int paneIndex,
    required _WorkspaceDropZone zone,
  }) {
    if (_session.dirtyPluginFiles.contains(tab)) {
      ScaffoldMessenger.maybeOf(context)?.showSnackBar(
        SnackBar(content: Text(context.l10n.workspacePluginUnsavedChanges)),
      );
      return;
    }
    final sourceTabs = _session.tabs.contains(tab)
        ? _session.tabs
        : (_session.secondaryTabs.contains(tab)
              ? _session.secondaryTabs
              : null);
    if (sourceTabs == null) {
      return;
    }
    setState(() {
      if (_session.splitAxis == null && zone != _WorkspaceDropZone.center) {
        if (identical(sourceTabs, _session.tabs)) {
          _session.tabs.remove(tab);
        }
        _session.splitAxis =
            zone == _WorkspaceDropZone.left || zone == _WorkspaceDropZone.right
            ? WorkspaceSplitAxis.vertical
            : WorkspaceSplitAxis.horizontal;
        _session.secondaryPaneFirst =
            zone == _WorkspaceDropZone.left || zone == _WorkspaceDropZone.top;
        _session.secondaryTabs
          ..clear()
          ..add(tab);
        _session.secondarySelectedIndex = 0;
        _session.selectedIndex = _clampSelectedIndex(
          _session.selectedIndex,
          _session.tabs,
        );
        _session.splitRatio = 0.5;
        return;
      }
      sourceTabs.remove(tab);
      final targetTabs = _tabsForPane(paneIndex);
      targetTabs.remove(tab);
      targetTabs.add(tab);
      _setSelectedIndexForPane(paneIndex, targetTabs.length - 1);
      _session.selectedIndex = _clampSelectedIndex(
        _session.selectedIndex,
        _session.tabs,
      );
      _session.secondarySelectedIndex = _clampSelectedIndex(
        _session.secondarySelectedIndex,
        _session.secondaryTabs,
      );
      _collapseEmptyPane();
    });
  }

  /// Removes one plugin tab from both pane lists and keeps their selection valid.
  void _removePluginFromPanes(String entryId) {
    _session.tabs.removeWhere((tab) => tab.pluginEntryId == entryId);
    _session.secondaryTabs.removeWhere((tab) => tab.pluginEntryId == entryId);
    _session.selectedIndex = _clampSelectedIndex(
      _session.selectedIndex,
      _session.tabs,
    );
    _session.secondarySelectedIndex = _clampSelectedIndex(
      _session.secondarySelectedIndex,
      _session.secondaryTabs,
    );
  }

  /// Updates the selected index belonging to a physical pane.
  void _setSelectedIndexForPane(int paneIndex, int index) {
    final tabs = _tabsForPane(paneIndex);
    final value = _clampSelectedIndex(index, tabs);
    if (identical(tabs, _session.tabs)) {
      _session.selectedIndex = value;
    } else {
      _session.secondarySelectedIndex = value;
    }
  }

  /// Registers presentation without granting the workspace task ownership.
  void _registerWebVisitControls() {
    for (final tabs in [_session.tabs, _session.secondaryTabs]) {
      tabs.removeWhere(
        (tab) =>
            tab.kind == WorkspaceTabKind.webVisit &&
            _webVisitSessionRegistry.sessionFor(
                  tab.webVisitRequest!.requestId,
                ) ==
                null,
      );
    }
    _session.selectedIndex = _clampSelectedIndex(
      _session.selectedIndex,
      _session.tabs,
    );
    _session.secondarySelectedIndex = _clampSelectedIndex(
      _session.secondarySelectedIndex,
      _session.secondaryTabs,
    );
    _webVisitSessionRegistry.setControls(
      owner: this,
      openWebVisitTab: _openWebVisitTab,
    );
  }

  /// Watches actual history summaries and rejects events from a replaced chat core.
  void _watchWorkspaceOverviewHistories() {
    final generation = ++_workspaceOverviewHistoryWatchGeneration;
    unawaited(_workspaceOverviewHistorySubscription?.cancel());
    _workspaceOverviewHistories = null;
    _workspaceOverviewHistoryError = null;
    _refreshWorkspaceOverviewContributions();
    _workspaceOverviewHistorySubscription = widget.chatCore
        .chatHistoryListItemsFlow()
        .listen(
          (histories) {
            if (!mounted ||
                generation != _workspaceOverviewHistoryWatchGeneration) {
              return;
            }
            _workspaceOverviewHistories =
                List<core_proxy.ChatHistoryListItem>.unmodifiable(histories);
            _workspaceOverviewHistoryError = null;
            _refreshWorkspaceOverviewContributions();
          },
          onError: (Object error, StackTrace stackTrace) {
            if (!mounted ||
                generation != _workspaceOverviewHistoryWatchGeneration) {
              return;
            }
            _workspaceOverviewHistories = null;
            _workspaceOverviewHistoryError = (
              error: error,
              stackTrace: stackTrace,
            );
            _refreshWorkspaceOverviewContributions();
          },
        );
  }

  /// Refreshes registered contributions using only the selected workspace summaries.
  void _refreshWorkspaceOverviewContributions() {
    if (!mounted) {
      return;
    }
    final historyError = _workspaceOverviewHistoryError;
    if (historyError != null) {
      _workspaceOverviewChatScope = null;
      _workspaceOverviewContributions.reportError(
        historyError.error,
        historyError.stackTrace,
      );
      return;
    }
    final histories = _workspaceOverviewHistories;
    final useEnglish = _workspaceOverviewUseEnglish;
    if (histories == null || useEnglish == null) {
      _workspaceOverviewChatScope = null;
      _workspaceOverviewContributions.awaitHistories();
      return;
    }
    final WorkspaceOverviewChatScope scope;
    try {
      scope = WorkspaceOverviewChatScope.fromHistories(
        histories: histories,
        currentChatId: widget.currentChatId,
        hasBoundWorkspace: widget.hasBoundWorkspace,
      );
    } catch (error, stackTrace) {
      _workspaceOverviewChatScope = null;
      _workspaceOverviewContributions.reportError(error, stackTrace);
      return;
    }
    _workspaceOverviewChatScope = scope;
    unawaited(
      _workspaceOverviewContributions.refresh(
        catalog: ToolPkgChatUiCatalog(
          clients: _coreClients,
          useEnglish: useEnglish,
        ),
        chats: scope.chats,
        contextKey: (
          widget.currentChatId,
          widget.workspacePath,
          scope.chats.firstOrNull?.workspaceId,
          useEnglish,
        ),
      ),
    );
  }

  /// Rebuilds the mounted overview for explicit loading, success, and error states.
  void _handleWorkspaceOverviewContributionsChanged() {
    if (!mounted) {
      return;
    }
    setState(() {});
  }

  /// Refreshes mounted folders shown by the workspace overview.
  Future<void> _refreshWorkspaceOverviewMountedFolders() async {
    final loadGeneration = ++_workspaceOverviewMountedFoldersLoadGeneration;
    if (!widget.hasBoundWorkspace) {
      setState(() {
        _workspaceOverviewMountedFolders = const <WorkspaceFileEntry>[];
        _workspaceOverviewMountedFoldersLoading = false;
        _workspaceOverviewMountedFoldersError = null;
      });
      return;
    }

    setState(() {
      _workspaceOverviewMountedFolders = const <WorkspaceFileEntry>[];
      _workspaceOverviewMountedFoldersLoading = true;
      _workspaceOverviewMountedFoldersError = null;
    });
    try {
      final entries = await widget.onListWorkspaceFiles('');
      final mountedFolders = entries
          .where((entry) => entry.isDirectory)
          .toList(growable: false);
      if (!mounted ||
          loadGeneration != _workspaceOverviewMountedFoldersLoadGeneration) {
        return;
      }
      setState(() {
        _workspaceOverviewMountedFolders =
            List<WorkspaceFileEntry>.unmodifiable(mountedFolders);
        _workspaceOverviewMountedFoldersLoading = false;
      });
    } catch (error, stackTrace) {
      debugPrint(
        'Failed to refresh workspace overview folders: $error\n$stackTrace',
      );
      if (!mounted ||
          loadGeneration != _workspaceOverviewMountedFoldersLoadGeneration) {
        return;
      }
      setState(() {
        _workspaceOverviewMountedFoldersLoading = false;
        _workspaceOverviewMountedFoldersError = error.toString();
      });
    }
  }

  /// Converts mounted folder entries into overview display models.
  List<WorkspaceMountedFolder> _workspaceOverviewMountedFolderModels() {
    final mountedFolders = <WorkspaceMountedFolder>[];
    for (final entry in _workspaceOverviewMountedFolders) {
      final name = entry.name.trim();
      final path = entry.path.trim();
      final relativePath = entry.relativePath.trim();
      if (name.isEmpty || path.isEmpty || relativePath.isEmpty) {
        continue;
      }
      mountedFolders.add(
        WorkspaceMountedFolder(
          name: name,
          path: path,
          relativePath: relativePath,
        ),
      );
    }
    return List<WorkspaceMountedFolder>.unmodifiable(mountedFolders);
  }

  /// Keeps host counts independent of plugin-owned contribution usage records.
  WorkspaceOverviewUsage _workspaceOverviewUsage() {
    final workspaceName = _workspaceOverviewChatScope?.workspaceName?.trim();
    return WorkspaceOverviewUsage(
      workspaceName: workspaceName == null || workspaceName.isEmpty
          ? null
          : workspaceName,
      conversationCount: _workspaceOverviewChatScope?.chats.length,
      contributions: _workspaceOverviewContributions.state,
      mountedFolders: _workspaceOverviewMountedFolderModels(),
      mountedFoldersLoading: _workspaceOverviewMountedFoldersLoading,
      mountedFoldersError: _workspaceOverviewMountedFoldersError,
    );
  }

  /// Selects a tab in the requested physical workspace pane.
  void _selectTab(int index, {int paneIndex = 0}) {
    setState(() {
      _setSelectedIndexForPane(paneIndex, index);
    });
    final tabs = _tabsForPane(paneIndex);
    if (index >= 0 && index < tabs.length) {
      final tab = tabs[index];
      if (tab.kind == WorkspaceTabKind.browser &&
          tab.browserSessionId != null &&
          tab.browserSessionId!.isNotEmpty) {
        try {
          WorkspaceBrowserViewStore.forOwner(
            tab.owner,
          ).selectSession(tab.browserSessionId!);
        } catch (_) {}
      }
    }
  }

  void _openSingletonTab(WorkspaceTab tab) {
    final existingIndex = _session.tabs.indexWhere(
      (item) => item.kind == tab.kind,
    );
    setState(() {
      if (existingIndex >= 0) {
        _session.tabs[existingIndex] = tab;
        _session.selectedIndex = existingIndex;
      } else {
        _session.tabs.add(tab);
        _session.selectedIndex = _session.tabs.length - 1;
      }
    });
  }

  /// Opens a page on the requested execution device.
  void _openBrowserTab({
    WorkspaceArtifactOwner? owner,
    String? url,
    String? localFilePath,
    String? workspaceHtmlPath,
    String? userAgent,
    Map<String, String>? headers,
  }) {
    unawaited(
      _openBrowserTabAsync(
        owner: owner,
        url: url,
        localFilePath: localFilePath,
        workspaceHtmlPath: workspaceHtmlPath,
        userAgent: userAgent,
        headers: headers,
      ),
    );
  }

  /// Adds an existing browser session with explicit device ownership.
  Future<void> _openBrowserSessionTab(
    WorkspaceBrowserTabState tabState, {
    WorkspaceArtifactOwner? owner,
    String? absolutePath,
    String? workspaceHtmlPath,
    String? userAgent,
    Map<String, String>? headers,
  }) async {
    owner ??= tabState.owner;
    owner ??= await _localArtifactOwner();
    if (!mounted) {
      return;
    }
    final existingIndex = _session.tabs.indexWhere(
      (item) =>
          item.kind == WorkspaceTabKind.browser &&
          item.browserSessionId == tabState.id &&
          WorkspaceArtifactOwner.sameDevice(item.owner, owner),
    );
    final title = tabState.title.trim().isNotEmpty
        ? tabState.title.trim()
        : (tabState.siteHost.isNotEmpty
              ? tabState.siteHost
              : context.l10n.browser);
    final tab = WorkspaceTab(
      kind: WorkspaceTabKind.browser,
      owner: owner,
      title: title,
      icon: Icons.public,
      browserSessionId: tabState.id,
      url: tabState.url,
      absolutePath: absolutePath,
      workspaceHtmlPath: workspaceHtmlPath,
      userAgent: userAgent,
      headers: headers,
    );
    setState(() {
      if (existingIndex >= 0) {
        _session.tabs[existingIndex] = tab;
        _session.selectedIndex = existingIndex;
      } else {
        _session.tabs.add(tab);
        _session.selectedIndex = _session.tabs.length - 1;
      }
    });
    WorkspaceBrowserViewStore.forOwner(owner).selectSession(tabState.id);
  }

  /// Creates the page and retains its device identity in the workspace tab.
  Future<void> _openBrowserTabAsync({
    WorkspaceArtifactOwner? owner,
    String? url,
    String? localFilePath,
    String? workspaceHtmlPath,
    String? userAgent,
    Map<String, String>? headers,
  }) async {
    try {
      owner ??= await _localArtifactOwner();
      if (!mounted) return;
      final store = WorkspaceBrowserViewStore.forOwner(owner);
      final htmlPath = workspaceHtmlPath?.trim();
      if (htmlPath != null && htmlPath.isNotEmpty) {
        final existingIndex = _session.tabs.indexWhere(
          (item) =>
              item.kind == WorkspaceTabKind.browser &&
              WorkspaceArtifactOwner.sameDevice(item.owner, owner) &&
              item.workspaceHtmlPath == htmlPath,
        );
        if (existingIndex >= 0) {
          setState(() {
            _session.selectedIndex = existingIndex;
          });
          final existingTab = _session.tabs[existingIndex];
          if (existingTab.browserSessionId != null) {
            store.selectSession(existingTab.browserSessionId!);
          }
          return;
        }
      } else {
        final filePath = localFilePath?.trim();
        if (filePath != null && filePath.isNotEmpty) {
          final existingIndex = _session.tabs.indexWhere(
            (item) =>
                item.kind == WorkspaceTabKind.browser &&
                WorkspaceArtifactOwner.sameDevice(item.owner, owner) &&
                item.absolutePath == filePath,
          );
          if (existingIndex >= 0) {
            setState(() {
              _session.selectedIndex = existingIndex;
            });
            final existingTab = _session.tabs[existingIndex];
            if (existingTab.browserSessionId != null) {
              store.selectSession(existingTab.browserSessionId!);
            }
            return;
          }
        }
      }

      final WorkspaceBrowserTabState tabState;
      if (htmlPath != null && htmlPath.isNotEmpty) {
        tabState = await store.openWorkspaceHtmlTab(htmlPath, initialUrl: url);
      } else {
        final filePath = localFilePath?.trim();
        if (filePath != null && filePath.isNotEmpty) {
          tabState = await store.openLocalFileTab(filePath);
        } else {
          tabState = await store.openTab(
            url: url,
            userAgent: userAgent,
            headers: headers,
          );
        }
      }
      if (!mounted) {
        return;
      }
      await _openBrowserSessionTab(
        tabState,
        owner: owner,
        absolutePath: localFilePath,
        workspaceHtmlPath: workspaceHtmlPath,
        userAgent: userAgent,
        headers: headers,
      );
    } catch (error, stackTrace) {
      ClientLogger.e(
        'open browser tab failed',
        tag: 'WorkspacePanel',
        error: error,
        stackTrace: stackTrace,
      );
      if (mounted) {
        AppToastController.instance.show(
          context.l10n.uiWorkspacePanelOpenBrowserTabAsync((error).toString()),
        );
      }
    }
  }

  /// Opens an explicit native target while retaining its device owner in tab identity.
  Future<void> _openDeviceSurface({
    WorkspaceDeviceSurfaceSelection? selection,
  }) async {
    try {
      if (selection == null) {
        final topology = await _coreClients.server.runtimeRemoteLinkService
            .deviceSpaceTopology();
        final device = topology.devices.firstWhere(
          (d) => d.deviceId == topology.currentDeviceId,
        );
        selection = WorkspaceDeviceSurfaceSelection.desktop(
          WorkspaceArtifactOwner.fromDevice(device, topology.currentDeviceId),
        );
      }
      if (!mounted) return;
      final chosen = selection;
      for (final tabs in [_session.tabs, _session.secondaryTabs]) {
        final index = tabs.indexWhere(
          (tab) =>
              tab.kind == WorkspaceTabKind.deviceSurface &&
              WorkspaceArtifactOwner.sameDevice(tab.owner, chosen.owner) &&
              tab.deviceWindowId == chosen.surface.windowId,
        );
        if (index >= 0) {
          setState(
            () => _setSelectedIndexForPane(
              identical(tabs, _session.tabs) ? 0 : 1,
              index,
            ),
          );
          return;
        }
      }
      setState(() {
        final identity = ++_session.tabIdentitySequence;
        _session.tabs.add(
          WorkspaceTab(
            kind: WorkspaceTabKind.deviceSurface,
            title: chosen.surface.windowId == null
                ? context.l10n.uiWorkspaceDeviceSurfaceContentSelectAction
                : chosen.surface.title,
            icon: Icons.desktop_windows,
            owner: chosen.owner,
            deviceWindowId: chosen.surface.windowId,
            identityToken: 'device-$identity',
          ),
        );
        _session.selectedIndex = _session.tabs.length - 1;
      });
    } catch (error) {
      if (mounted) {
        AppToastController.instance.show(
          context.l10n.uiWorkspacePanelOpenDeviceSurface((error).toString()),
        );
      }
    }
  }

  /// Updates the artifact target while preserving its tab and mounted connection.
  void _updateDeviceSurfaceTarget(
    WorkspaceTab tab,
    String? windowId,
    String title,
  ) {
    if (!mounted) return;
    for (final tabs in [_session.tabs, _session.secondaryTabs]) {
      final index = tabs.indexWhere(
        (entry) =>
            entry.kind == WorkspaceTabKind.deviceSurface &&
            entry.identityToken == tab.identityToken,
      );
      if (index < 0) continue;
      setState(
        () => tabs[index] = WorkspaceTab(
          kind: WorkspaceTabKind.deviceSurface,
          title: title,
          icon: tab.icon,
          owner: tab.owner,
          deviceWindowId: windowId,
          identityToken: tab.identityToken,
        ),
      );
      return;
    }
  }

  /// Opens a desktop/window picker populated through each owner's existing route.
  Future<void> _chooseDeviceSurface() async {
    final selection = await showWorkspaceDeviceSurfacePicker(context);
    if (selection != null && mounted) {
      await _openDeviceSurface(selection: selection);
    }
  }

  /// Opens an observer tab for an existing runtime visit.
  void _openWebVisitTab(WebVisitRequest request) {
    final existing = [..._session.tabs, ..._session.secondaryTabs]
        .where((tab) => tab.webVisitRequest?.requestId == request.requestId)
        .firstOrNull;
    final tab =
        existing ??
        WorkspaceTab(
          kind: WorkspaceTabKind.webVisit,
          title: _webVisitTabTitle(request),
          icon: Icons.travel_explore,
          webVisitRequest: request,
        );
    if (existing == null) {
      setState(() {
        _session.tabs.add(tab);
        _session.selectedIndex = _session.tabs.length - 1;
      });
    }
    final task = _webVisitSessionRegistry.sessionFor(request.requestId);
    if (task != null) {
      unawaited(
        task.response.then((_) {
          if (!mounted) return;
          WidgetsBinding.instance.addPostFrameCallback((_) {
            if (mounted) _finishWebVisitTab(tab);
          });
          WidgetsBinding.instance.scheduleFrame();
        }),
      );
    }
  }

  String _webVisitTabTitle(WebVisitRequest request) {
    final uri = Uri.tryParse(request.url.trim());
    if (uri != null && uri.host.isNotEmpty) {
      return uri.host;
    }
    return 'visit_web';
  }

  /// Builds one tab's content with callbacks bound to its physical pane.
  Widget _buildTabContent(WorkspaceTab tab, {int paneIndex = 0}) {
    return WorkspaceTabContent(
      tab: tab,
      pluginHostState: {
        ..._session.pluginHostState,
        'workspaceId': _workspaceOverviewChatScope?.chats.firstOrNull?.workspaceId,
        'workspaceFolders': [
          for (final folder in _workspaceOverviewMountedFolders)
            {'name': folder.name, 'path': folder.path},
        ],
      },
      workspacePath: widget.workspacePath,
      fileDirectory: widget.fileDirectory,
      workspaceUsage: _workspaceOverviewUsage(),
      terminalSessionCountListenable: _terminalSessionCount,
      browserSessionCountListenable: _browserSessionCount,
      onListWorkspaceFiles: widget.onListWorkspaceFiles,
      onMutateWorkspaceFile: widget.onMutateWorkspaceFile == null
          ? null
          : _mutateWorkspaceFile,
      fileClipboard: _fileClipboard,
      onListWorkspaceBindingDirectories:
          widget.onListWorkspaceBindingDirectories,
      onMutateBindingDirectory: (operation, path, destination) => _coreClients
          .application
          .workspaceService()
          .mutateWorkspaceBindingDirectory(
            operation: operation.name,
            path: path,
            destinationPath: destination,
          ),
      onReadWorkspaceTextFile: widget.onReadWorkspaceTextFile,
      onChooseFileOpener: () => _chooseFileOpener(tab),
      onFileQuote: (text) {
        final input = tab.pluginPresentation?.input;
        if (mounted &&
            _containsWorkspaceTab(tab) &&
            input is Map &&
            input['chatId'] == widget.currentChatId) {
          widget.onFileQuote?.call(tab.title, text);
        }
      },
      onFileDirty: (dirty) {
        if (!_containsWorkspaceTab(tab)) return;
        if (dirty) {
          _session.dirtyPluginFiles.add(tab);
        } else {
          _session.dirtyPluginFiles.remove(tab);
        }
      },
      onReadWorkspaceFileBytes: widget.onReadWorkspaceFileBytes,
      onWriteWorkspaceFileBytes: widget.onWriteWorkspaceFileBytes,
      onOpenWorkspaceFile: widget.onOpenWorkspaceFile,
      onOpenFile: _openFileTab,
      onOpenFolder: _openMountedFolder,
      onUnmountFolder: _showUnmountFolderDialog,
      onAddFolder: _addWorkspaceFolder,
      filesListingRevision: _filesListingRevision,
      fileChanges: _fileChanges,
      onWatchWorkspaceDirectory: _watchDirectory,
      terminalSessionsListenable: _terminalSessionsNotifier,
      onOpenTerminal: _createAndOpenTerminalSession,
      onOpenDeviceSurface: _openDeviceSurface,
      onChooseDeviceSurface: _chooseDeviceSurface,
      onDeviceSurfaceTargetChanged: (windowId, title) =>
          _updateDeviceSurfaceTarget(tab, windowId, title),
      deviceSurfaces: [
        ..._session.tabs,
        ..._session.secondaryTabs,
      ].where((entry) => entry.kind == WorkspaceTabKind.deviceSurface).toList(),
      onSelectDeviceSurface: (surface) {
        final pane = _session.secondaryTabs.contains(surface) ? 1 : 0;
        final index = _tabsForPane(pane).indexOf(surface);
        if (index >= 0) setState(() => _setSelectedIndexForPane(pane, index));
      },
      onCloseDeviceSurface: (surface) => _closeWorkspaceTab(
        surface,
        paneIndex: _session.secondaryTabs.contains(surface) ? 1 : 0,
      ),
      onChooseTerminal: _chooseAndOpenTerminalSession,
      onOpenTerminalSessions: _showTerminalSessionPicker,
      onOpenBrowserSessions: _showBrowserSessionPicker,
      onOpenBrowser: _openBrowserTab,
      onSelectTerminalSession: _openTerminalSessionTab,
      onCloseTerminalSession: _handleCloseTerminalSession,
      onSelectBrowserTab: _openBrowserSessionTab,
      onCloseBrowserSession: _handleCloseBrowserSession,
      pluginHomeContent: EmbeddedPluginSurfaceHost(
        catalog: _embeddedContributions,
        surface: 'workspace_home',
        instanceIdentity: (widget.currentChatId, widget.workspacePath),
        hostState: {
          ..._session.pluginHostState,
          'workspacePath': widget.workspacePath,
        },
        entryPadding: const EdgeInsets.only(bottom: 12),
      ),
      onCloseCurrentTab: () => _closeWorkspaceTab(tab, paneIndex: paneIndex),
      onOpenWorkspaceCreator: _showCreateWorkspaceDialog,
      onBindWorkspace: _bindWorkspaceFolder,
      onUnbindWorkspace: _showUnbindWorkspaceDialog,
      onChooseExistingWorkspace: _chooseExistingWorkspace,
      splitMarkdownContent: (content) =>
          widget.chatCore.splitMarkdownContent(content: content),
    );
  }

  /// Creates the configured default immediately when the user presses the plus button.
  Future<void> _createAndOpenTerminalSession() async {
    final info = await _terminalSessions.terminalInfo();
    if (!mounted) return;
    final terminal = info.types.firstWhere(
      (entry) =>
          entry.terminal == info.terminal &&
          entry.terminalType == info.terminalType,
    );
    await _launchTerminalProfile(terminal);
  }

  /// Opens device-space sessions and device-specific creation actions.
  Future<void> _chooseAndOpenTerminalSession() =>
      _showDeviceSessions(terminal: true);

  /// Resolves the authoritative local device for newly created artifacts.
  Future<WorkspaceArtifactOwner> _localArtifactOwner() async {
    final topology = await _coreClients.server.runtimeRemoteLinkService
        .deviceSpaceTopology();
    final device = topology.devices.firstWhere(
      (device) => device.deviceId == topology.currentDeviceId,
    );
    final owner = WorkspaceArtifactOwner.fromDevice(
      device,
      topology.currentDeviceId,
    );
    _browserViewStore.owner = owner;
    return owner;
  }

  /// Attaches, creates, or closes sessions on the device selected by the dropdown.
  Future<void> _showDeviceSessions({required bool terminal}) async {
    try {
      final selection = await showWorkspaceDeviceSessionPicker(
        context,
        terminal: terminal,
      );
      if (!mounted || selection == null) return;
      final owner = selection.owner;
      final terminalSession = selection.terminal;
      final browserSession = selection.browser;
      if (terminalSession != null) {
        if (selection.close) {
          await _closeManualTerminalSession(
            terminalSession.sessionId,
            owner: owner,
          );
          if (!mounted) return;
          _removeTerminalTabsForSession(
            terminalSession.sessionId,
            owner: owner,
          );
          await _refreshTerminalSessionEntries();
        } else {
          await _openTerminalSessionTab(terminalSession, owner: owner);
        }
      } else if (browserSession != null) {
        final store = WorkspaceBrowserViewStore.forOwner(owner);
        if (selection.close) {
          await BrowserSessions(
            targetNodeId: owner.nodeId,
          ).close(browserSession.sessionId);
          store.detachSession(browserSession.sessionId);
        } else {
          final tab = await store.attachSession(browserSession);
          await _openBrowserSessionTab(tab, owner: owner);
        }
      } else if (terminal) {
        final info = await WorkspaceTerminalSessions(
          targetNodeId: owner.nodeId,
        ).terminalInfo();
        if (!mounted) return;
        final profile = await _selectTerminalType(info);
        if (!mounted || profile == null) return;
        await _launchTerminalProfile(profile, owner: owner);
      } else {
        final tab = await WorkspaceBrowserViewStore.forOwner(owner).openTab();
        await _openBrowserSessionTab(tab, owner: owner);
      }
    } catch (error) {
      if (mounted) AppToastController.instance.show(error.toString());
    }
  }

  /// Starts the selected immutable profile in the current conversation's file directory.
  Future<void> _launchTerminalProfile(
    core_proxy.RuntimeTerminalTypeInfo terminal, {
    WorkspaceArtifactOwner? owner,
  }) async {
    owner ??= await _localArtifactOwner();
    if (!mounted) return;
    final executionOwner = owner;
    final sessionsClient = WorkspaceTerminalSessions(
      targetNodeId: executionOwner.nodeId,
    );
    final name = TerminalLabels.runtimeName(context.l10n, terminal);
    await launchWorkspaceTerminal(
      context: context,
      terminal: terminal.terminal,
      terminalType: terminal.terminalType,
      launch: () async {
        final sessionId = await sessionsClient.startPtySession(
          sessionName: '${_nextManualTerminalSessionName()} · $name',
          terminal: terminal.terminal,
          terminalType: terminal.terminalType,
          workingDirectory: _manualTerminalWorkingDirectory(),
          rows: 24,
          columns: 80,
        );
        final sessions = await sessionsClient.listSessions();
        final session = sessions.firstWhere(
          (item) => item.sessionId == sessionId,
        );
        if (!mounted) {
          return;
        }
        if (executionOwner.isLocal) _updateTerminalSessionEntries(sessions);
        await _openTerminalSessionTab(session, owner: executionOwner);
      },
    );
  }

  /// Prompts the user to choose one terminal implementation exposed by the active host.
  Future<core_proxy.RuntimeTerminalTypeInfo?> _selectTerminalType(
    core_proxy.RuntimeTerminalInfo terminalInfo,
  ) {
    return showDialog<core_proxy.RuntimeTerminalTypeInfo>(
      context: context,
      builder: (context) {
        final l10n = context.l10n;
        return WorkspaceArtifactPicker(
          title: l10n.terminalProfileSelect,
          closeLabel: l10n.cancel,
          child: !terminalInfo.types.any((item) => item.available)
              ? WorkspaceArtifactPickerStatus(l10n.terminalProfilesUnavailable)
              : Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    for (final item in terminalInfo.types)
                      ListTile(
                        enabled: item.available,
                        leading: const Icon(Icons.terminal),
                        title: Text(TerminalLabels.runtimeName(l10n, item)),
                        subtitle: Text(
                          TerminalLabels.interpreter(l10n, item.terminalType),
                        ),
                        selected:
                            item.available &&
                            item.terminal == terminalInfo.terminal &&
                            item.terminalType == terminalInfo.terminalType,
                        onTap: item.available
                            ? () => Navigator.pop(context, item)
                            : null,
                      ),
                  ],
                ),
        );
      },
    );
  }

  /// Returns a VFS locator whose filesystem is resolved by the selected terminal host.
  String _manualTerminalWorkingDirectory() {
    final directory =
        widget.fileDirectory?.trim() ?? widget.workspacePath?.trim();
    if (directory == null || directory.isEmpty) {
      throw StateError(
        context.l10n.uiWorkspacePanelManualTerminalWorkingDirectory,
      );
    }
    return directory;
  }

  int _manualTerminalSequence = 0;

  /// Numbers sessions independently of their displayed language or authored names.
  String _nextManualTerminalSessionName() {
    if (_manualTerminalSequence < _terminalSessionEntries.length) {
      _manualTerminalSequence = _terminalSessionEntries.length;
    }
    _manualTerminalSequence++;
    return context.l10n.uiWorkspacePanelNextManualTerminalSessionName(
      (_manualTerminalSequence).toString(),
    );
  }

  /// Opens all online devices' terminal sessions.
  Future<void> _showTerminalSessionPicker() =>
      _showDeviceSessions(terminal: true);

  /// Opens all online devices' browser sessions.
  Future<void> _showBrowserSessionPicker() =>
      _showDeviceSessions(terminal: false);

  void _updateTerminalSessionEntries(
    List<WorkspaceTerminalSessionInfo> sessions,
  ) {
    _terminalSessionEntries = sessions;
    _terminalSessionCount.value =
        sessions.length + _remoteTerminalEntries.length;
    _terminalSessionsNotifier.value = [
      ...sessions,
      ..._remoteTerminalEntries.values,
    ];
  }

  Future<void> _handleCloseTerminalSession(
    WorkspaceTerminalSessionInfo session,
  ) async {
    await _closeManualTerminalSession(session.sessionId, owner: session.owner);
    if (!mounted) return;
    _removeTerminalTabsForSession(session.sessionId, owner: session.owner);
    await _refreshTerminalSessionEntries();
  }

  /// Closes the selected browser artifact on its owning device.
  Future<void> _handleCloseBrowserSession(
    WorkspaceBrowserTabState browser,
  ) async {
    final store = WorkspaceBrowserViewStore.forOwner(browser.owner);
    await BrowserSessions(
      targetNodeId: browser.owner?.nodeId,
    ).close(browser.id);
    store.detachSession(browser.id);
  }

  /// Retains the last snapshot when a background refresh cannot reach the host.
  Future<void> _refreshTerminalSessionEntries() async {
    try {
      final sessions = await _terminalSessions.listSessions();
      if (!mounted) {
        return;
      }
      _updateTerminalSessionEntries(sessions);
    } catch (error, stackTrace) {
      debugPrint('Failed to refresh terminal sessions: $error\n$stackTrace');
    }
  }

  /// Updates the browser session counter from the owner registry.
  void _handleBrowserSessionRegistryChanged() {
    final sessions = _browserSessionRegistry.sessions;
    _browserSessionCount.value = sessions.length;
    for (final session in sessions) {
      if (_browserViewStore.tabById(session.sessionId) == null &&
          _attachingBrowserSessions.add(session.sessionId)) {
        unawaited(_attachOwnerBrowserSession(session));
      }
    }
  }

  /// Attaches sessions created by automation after the workspace was loaded.
  Future<void> _attachOwnerBrowserSession(
    WorkspaceBrowserSessionInfo session,
  ) async {
    try {
      await _browserViewStore.ensureLoaded();
      if (!mounted ||
          !_browserSessionRegistry.sessions.any(
            (current) => current.sessionId == session.sessionId,
          )) {
        return;
      }
      if (_browserViewStore.tabById(session.sessionId) == null) {
        await _browserViewStore.attachSession(
          session.toRuntimeBrowserSessionInfo(),
          select: false,
        );
      }
    } catch (error, stackTrace) {
      debugPrint('Failed to attach browser session: $error\n$stackTrace');
    } finally {
      _attachingBrowserSessions.remove(session.sessionId);
    }
  }

  /// Synchronizes open browser tab titles and removes closed browser sessions.
  void _handleBrowserViewStoreChanged() {
    if (!mounted) {
      return;
    }
    bool needsSetState = false;

    for (final paneIndex in <int>[0, 1]) {
      final tabs = _tabsForPane(paneIndex);
      for (int i = tabs.length - 1; i >= 0; i--) {
        final tab = tabs[i];
        if (tab.kind == WorkspaceTabKind.browser &&
            tab.browserSessionId != null &&
            tab.browserSessionId!.isNotEmpty) {
          final sessionState = WorkspaceBrowserViewStore.forOwner(
            tab.owner,
          ).tabById(tab.browserSessionId!);
          if (sessionState == null) {
            tabs.removeAt(i);
            final selectedIndex = _selectedIndexForPane(paneIndex);
            if (selectedIndex >= tabs.length) {
              _setSelectedIndexForPane(
                paneIndex,
                (tabs.length - 1).clamp(0, tabs.length - 1),
              );
            }
            needsSetState = true;
          } else {
            final newTitle = sessionState.title.trim().isNotEmpty
                ? sessionState.title.trim()
                : (sessionState.siteHost.isNotEmpty
                      ? sessionState.siteHost
                      : context.l10n.browser);
            if (tab.title != newTitle || tab.url != sessionState.url) {
              tabs[i] = WorkspaceTab(
                kind: tab.kind,
                title: newTitle,
                icon: tab.icon,
                closable: tab.closable,
                browserSessionId: tab.browserSessionId,
                owner: tab.owner,
                url: sessionState.url,
                absolutePath: tab.absolutePath,
                workspaceHtmlPath: tab.workspaceHtmlPath,
                userAgent: tab.userAgent,
                headers: tab.headers,
              );
              needsSetState = true;
            }
          }
        }
      }
    }
    if (needsSetState) {
      setState(() {
        _collapseEmptyPane();
      });
    }
  }

  /// Removes closed terminal sessions from both tab groups.
  void _removeTerminalTabsForSession(
    String sessionId, {
    WorkspaceArtifactOwner? owner,
  }) {
    final selectedTab = _session.tabs[_session.selectedIndex];
    setState(() {
      _session.tabs.removeWhere(
        (tab) =>
            tab.terminalSessionId == sessionId &&
            WorkspaceArtifactOwner.sameDevice(tab.owner, owner),
      );
      final secondarySelected = _session.secondaryTabs.isEmpty
          ? null
          : _session.secondaryTabs[_session.secondarySelectedIndex];
      _session.secondaryTabs.removeWhere(
        (tab) =>
            tab.terminalSessionId == sessionId &&
            WorkspaceArtifactOwner.sameDevice(tab.owner, owner),
      );
      _session.secondarySelectedIndex = _clampSelectedIndex(
        secondarySelected == null
            ? 0
            : _session.secondaryTabs.indexOf(secondarySelected),
        _session.secondaryTabs,
      );
      _collapseEmptyPane();
      final preservedIndex = _session.tabs.indexOf(selectedTab);
      if (preservedIndex >= 0) {
        _session.selectedIndex = preservedIndex;
      } else {
        _session.selectedIndex = _session.selectedIndex
            .clamp(0, _session.tabs.length - 1)
            .toInt();
      }
    });
  }

  /// Opens a terminal artifact keyed by both its owner and its host session.
  Future<void> _openTerminalSessionTab(
    core_proxy.RuntimeTerminalSessionInfo session, {
    WorkspaceArtifactOwner? owner,
  }) async {
    owner ??= session is WorkspaceTerminalSessionInfo ? session.owner : null;
    owner ??= await _localArtifactOwner();
    if (!mounted) return;
    if (!owner.isLocal) {
      _remoteTerminalEntries[(owner.nodeId, session.sessionId)] =
          WorkspaceTerminalSessionInfo.fromCore(session, owner: owner);
      _updateTerminalSessionEntries(_terminalSessionEntries);
    }
    final existingIndex = _session.tabs.indexWhere(
      (tab) =>
          tab.terminalSessionId == session.sessionId &&
          WorkspaceArtifactOwner.sameDevice(tab.owner, owner),
    );
    final tab = WorkspaceTab(
      kind: WorkspaceTabKind.terminal,
      owner: owner,
      title: session.title,
      icon: Icons.terminal,
      terminalSessionId: session.sessionId,
      terminalType: session.terminalType,
      terminalWorkingDir: session.workingDir,
    );
    setState(() {
      if (existingIndex >= 0) {
        _session.tabs[existingIndex] = tab;
        _session.selectedIndex = existingIndex;
      } else {
        _session.tabs.add(tab);
        _session.selectedIndex = _session.tabs.length - 1;
      }
    });
  }

  /// Shows the workspace creation dialog without opening a setup tab.
  void _showCreateWorkspaceDialog() {
    final chatId = widget.currentChatId;
    showDialog<void>(
      context: context,
      builder: (dialogContext) => WorkspaceCreateDialog(
        onCreateWorkspace: (name, folderSource) {
          if (widget.currentChatId != chatId) {
            throw StateError(dialogContext.l10n.workspaceCurrentChatSwitched);
          }
          return _createWorkspace(name, folderSource);
        },
      ),
    );
  }

  /// Confirms detaching only this chat, keeping workspace files intact.
  Future<void> _showUnbindWorkspaceDialog() async {
    final chatId = widget.currentChatId;
    if (_workspaceUnbindDialogOpen || chatId == null) {
      return;
    }
    final workspacePath = widget.workspacePath;
    final onUnbindWorkspace = widget.onUnbindWorkspace;
    _workspaceUnbindDialogOpen = true;
    try {
      await showDialog<void>(
        context: context,
        barrierDismissible: false,
        builder: (context) => WorkspaceUnbindDialog(
          onUnbindWorkspace: () async {
            // A chat switch while the confirmation is open must not detach
            // the newly selected chat or a different workspace binding.
            if (!mounted ||
                widget.currentChatId != chatId ||
                widget.workspacePath != workspacePath) {
              throw StateError(context.l10n.workspaceUnbindChanged);
            }
            await onUnbindWorkspace();
          },
        ),
      );
    } finally {
      _workspaceUnbindDialogOpen = false;
    }
  }

  /// Confirms removing a folder and closes views that depend on its workspace paths.
  Future<void> _showUnmountFolderDialog(WorkspaceMountedFolder folder) async {
    final chatId = widget.currentChatId;
    if (chatId == null) return;
    final workspacePath = widget.workspacePath;
    final session = _session;
    final path = folder.relativePath;
    bool affected(WorkspaceTab tab) {
      final file = tab.filePath;
      return file == path || file?.startsWith('$path/') == true;
    }

    await showDialog<void>(
      context: context,
      barrierDismissible: false,
      builder: (context) => WorkspaceUnbindDialog(
        folderName: folder.name,
        onUnbindWorkspace: () async {
          final l10n = context.l10n;
          if (!mounted ||
              widget.currentChatId != chatId ||
              widget.workspacePath != workspacePath ||
              !identical(_session, session)) {
            throw StateError(l10n.workspaceUnbindChanged);
          }
          if (session.hasUnsavedFolderEdits(path)) {
            throw StateError(l10n.workspacePluginUnsavedChanges);
          }
          await widget.chatCore.unmountChatWorkspaceFolder(
            chatId: chatId,
            folderName: folder.name,
            folderPath: folder.path,
          );
          if (!mounted ||
              !identical(_session, session) ||
              widget.currentChatId != chatId) {
            return;
          }
          setState(() {
            _removeWorkspaceFileTabs(affected);
            _fileClipboard.value = null;
            _filesListingRevision++;
          });
          await _refreshWorkspaceOverviewMountedFolders();
        },
      ),
    );
  }

  /// Keeps open documents on their new path and removes previews of deleted files.
  Future<void> _mutateWorkspaceFile(
    WorkspaceFileOperation operation,
    String path,
    String? destination,
  ) async {
    final chatId = widget.currentChatId;
    bool affected(WorkspaceTab tab) =>
        (tab.kind == WorkspaceTabKind.filePreview ||
            tab.kind == WorkspaceTabKind.files) &&
        (tab.filePath == path || tab.filePath?.startsWith('$path/') == true);
    if (operation != WorkspaceFileOperation.copy &&
        _session.dirtyPluginFiles.any(affected)) {
      throw StateError(context.l10n.workspacePluginUnsavedChanges);
    }
    if (operation != WorkspaceFileOperation.copy &&
        [
          ..._session.tabs,
          ..._session.secondaryTabs,
        ].any((tab) => affected(tab) && tab.textDocument?.isSaving == true)) {
      throw StateError(context.l10n.workspaceFileSaving);
    }
    await widget.onMutateWorkspaceFile!(operation, path, destination);
    if (!mounted ||
        widget.currentChatId != chatId ||
        (operation == WorkspaceFileOperation.copy ||
            operation == WorkspaceFileOperation.createFile ||
            operation == WorkspaceFileOperation.createDirectory)) {
      return;
    }
    WorkspaceFileEntry? destinationEntry;
    if (destination != null) {
      final slash = destination.lastIndexOf('/');
      try {
        final siblings = await widget.onListWorkspaceFiles(
          slash < 0 ? '' : destination.substring(0, slash),
        );
        destinationEntry = siblings
            .where((entry) => entry.relativePath == destination)
            .firstOrNull;
      } catch (_) {
        // The mutation already succeeded. Relative paths still allow reading and
        // saving if the destination's listing is temporarily unavailable.
      }
    }
    if (!mounted || widget.currentChatId != chatId) return;
    setState(() {
      if (operation == WorkspaceFileOperation.delete) {
        _removeWorkspaceFileTabs(affected);
        return;
      }
      for (var pane = 0; pane < 2; pane++) {
        final tabs = _tabsForPane(pane);
        for (var index = tabs.length - 1; index >= 0; index--) {
          final tab = tabs[index];
          if (!affected(tab)) continue;
          final suffix = tab.filePath!.substring(path.length);
          tabs[index] = tab.withFileLocation(
            '$destination$suffix',
            destinationEntry == null ? null : '${destinationEntry.path}$suffix',
          );
        }
      }
      _collapseEmptyPane();
    });
  }

  /// Removes matching tabs from both panes and keeps selection within bounds.
  void _removeWorkspaceFileTabs(bool Function(WorkspaceTab) affected) {
    for (var pane = 0; pane < 2; pane++) {
      final tabs = _tabsForPane(pane);
      for (var index = tabs.length - 1; index >= 0; index--) {
        if (!affected(tabs[index])) continue;
        final selected = _selectedIndexForPane(pane);
        tabs.removeAt(index);
        if (selected >= index) _setSelectedIndexForPane(pane, selected - 1);
      }
    }
    _collapseEmptyPane();
  }

  /// Subscribes on the device encoded in the canonical VFS address.
  Stream<int> _watchDirectory(String address) {
    final separator = address.indexOf('://');
    final node = separator < 0 ? null : address.substring(0, separator);
    final path = separator < 0
        ? address
        : '/${address.substring(separator + 3)}';
    return _coreClients.servicesWorkspaceFileObserver
        .fileChangesFlow(path: path, targetNodeId: node)
        .map((change) {
          if (change.error case final String error) throw StateError(error);
          return change.revision;
        });
  }

  /// Reconciles subscriptions when the current chat's mount records change.
  void _watchWorkspaceFiles() {
    final generation = ++_fileWatchGeneration;
    unawaited(_workspaceFoldersSubscription?.cancel());
    for (final subscription in _folderFileWatches.values) {
      unawaited(subscription.cancel());
    }
    _folderFileWatches.clear();
    final chatId = widget.currentChatId;
    if (chatId == null) return;
    _workspaceFoldersSubscription = _coreClients.application
        .workspaceService()
        .workspaceFoldersFlow(chatId: chatId)
        .listen(
          (folders) {
            if (!mounted || generation != _fileWatchGeneration) return;
            final paths = widget.hasBoundWorkspace
                ? folders.map((folder) => folder.path).toSet()
                : {
                    if (widget.fileDirectory case final String path
                        when path.isNotEmpty)
                      path,
                  };
            for (final path in _folderFileWatches.keys.toList()) {
              if (!paths.contains(path)) {
                unawaited(_folderFileWatches.remove(path)!.cancel());
              }
            }
            for (final path in paths) {
              _folderFileWatches.putIfAbsent(
                path,
                () => _watchDirectory(path).listen(
                  (_) {
                    if (mounted && generation == _fileWatchGeneration) {
                      _scheduleFileChange();
                    }
                  },
                  onError: (Object error, StackTrace stack) {
                    debugPrint(
                      'Workspace folder watch failed for $path: $error',
                    );
                  },
                ),
              );
            }
            ++_workspaceOverviewMountedFoldersLoadGeneration;
            setState(() {
              _workspaceOverviewMountedFolders = List.unmodifiable(folders);
              _workspaceOverviewMountedFoldersLoading = false;
              _workspaceOverviewMountedFoldersError = null;
            });
            _scheduleFileChange();
          },
          onError: (Object error, StackTrace stack) {
            if (!mounted || generation != _fileWatchGeneration) return;
            setState(
              () => _workspaceOverviewMountedFoldersError = error.toString(),
            );
          },
        );
  }

  /// Coalesces committed changes delivered in one event turn without creating a timer.
  void _scheduleFileChange() {
    if (!mounted || _fileChangeScheduled) return;
    _fileChangeScheduled = true;
    scheduleMicrotask(() {
      _fileChangeScheduled = false;
      if (!mounted) return;
      _fileChanges.value++;
      unawaited(_refreshOpenDocuments());
    });
  }

  /// Refreshes clean documents without overwriting edits made during a pending read.
  Future<void> _refreshOpenDocuments() async {
    _documentsChanged = true;
    if (!mounted || _refreshingDocuments) return;
    _refreshingDocuments = true;
    final session = _session;
    final chatId = widget.currentChatId;
    try {
      do {
        _documentsChanged = false;
        for (final tab in [...session.tabs, ...session.secondaryTabs]) {
          final document = tab.textDocument;
          if (document == null ||
              document.isDirty ||
              document.isSaving ||
              tab.filePath == null) {
            continue;
          }
          final text = document.text;
          try {
            final updated = await widget.onReadWorkspaceTextFile(tab.filePath!);
            if (!mounted ||
                !identical(session, _session) ||
                widget.currentChatId != chatId) {
              return;
            }
            if ([...session.tabs, ...session.secondaryTabs].contains(tab)) {
              document.refreshText(updated, text);
            }
          } catch (error) {
            debugPrint('Workspace document refresh failed: $error');
          }
        }
      } while (mounted && _documentsChanged);
    } finally {
      _refreshingDocuments = false;
      if (mounted && _documentsChanged) unawaited(_refreshOpenDocuments());
    }
  }

  /// Opens the shared explorer with the selected mounted folder expanded.
  void _openMountedFolder(WorkspaceMountedFolder folder) {
    final relativePath = folder.relativePath.trim();
    final title = folder.name.trim();
    setState(() {
      _session.tabIdentitySequence += 1;
      _session.tabs.add(
        WorkspaceTab(
          kind: WorkspaceTabKind.files,
          title: title,
          icon: Icons.folder_outlined,
          filePath: relativePath,
          identityToken: 'mounted-folder-$_session.tabIdentitySequence',
        ),
      );
      _session.selectedIndex = _session.tabs.length - 1;
    });
  }

  /// Opens the workspace folder picker for binding or mounting.
  void _openWorkspaceBindingPickerTab() {
    final l10n = context.l10n;
    _openSingletonTab(
      WorkspaceTab(
        kind: WorkspaceTabKind.workspacePicker,
        title: widget.hasBoundWorkspace ? l10n.workspaceAddFolderTitle : '',
        icon: Icons.folder_open_outlined,
      ),
    );
  }

  /// Separates system-authorized mounts, direct storage selection and internal creation.
  Future<void> _addWorkspaceFolder(WorkspaceFolderAction action) async {
    switch (action) {
      case WorkspaceFolderAction.external:
        final chatId = widget.currentChatId;
        try {
          final source = await OperitFolderAccess.pickWorkspaceDirectory();
          if (mounted && widget.currentChatId == chatId && source != null) {
            await _bindWorkspaceFolder(source.encode());
          }
        } catch (error) {
          if (mounted) AppToastController.instance.show(error.toString());
        }
      case WorkspaceFolderAction.storage:
        _openWorkspaceBindingPickerTab();
      case WorkspaceFolderAction.internal:
        await _createMissingInternalFolder();
    }
  }

  /// Binds an application-registered workspace by identity without mounting a folder.
  Future<void> _chooseExistingWorkspace() async {
    final chatId = widget.currentChatId;
    if (chatId == null) return;
    try {
      final workspaces = await _coreClients.application
          .workspaceService()
          .listWorkspaces();
      if (!mounted || widget.currentChatId != chatId) return;
      final id = await showDialog<String>(
        context: context,
        builder: (dialogContext) => WorkspacePickerDialog(
          workspaces: workspaces,
          title: dialogContext.l10n.workspaceSelectExisting,
          onDeleteWorkspace: (workspace) async {
            await widget.chatCore.deleteWorkspace(
              workspaceId: workspace.id,
            );
            _refreshWorkspaceFolders(chatId);
          },
          onRemoveWorkspaceTag: (workspace) async {
            await widget.chatCore.removeWorkspaceTag(
              workspaceId: workspace.id,
            );
            _refreshWorkspaceFolders(chatId);
          },
        ),
      );
      if (!mounted || widget.currentChatId != chatId || id == null) return;
      await widget.chatCore.moveChatToWorkspace(
        chatId: chatId,
        workspaceId: id,
      );
    } catch (error) {
      if (mounted) AppToastController.instance.show(error.toString());
    }
  }

  /// Binds or mounts the selected folder, then shows the workspace file tree.
  Future<void> _bindWorkspaceFolder(String workspace) async {
    final chatId = widget.currentChatId;
    if (chatId == null) throw StateError('No current chat');
    await widget.chatCore.bindChatToWorkspace(
      chatId: chatId,
      workspace: workspace,
    );
    _refreshWorkspaceFolders(chatId);
  }

  /// Creates a named workspace, optionally rooted at a user-selected folder,
  /// and switches the workspace panel back to files.
  Future<void> _createWorkspace(String name, String? folderSource) async {
    final chatId = widget.currentChatId;
    if (chatId == null) throw StateError('No current chat');
    if (folderSource != null) {
      await widget.chatCore.createAndBindWorkspaceFromFolder(
        chatId: chatId,
        name: name,
        source: folderSource,
      );
    } else {
      await widget.chatCore.createAndBindWorkspace(chatId: chatId, name: name);
    }
    _refreshWorkspaceFolders(chatId);
  }

  /// Completes the registered workspace's missing storage scope without accepting another name.
  Future<void> _createMissingInternalFolder() async {
    final chatId = widget.currentChatId;
    if (chatId == null) return;
    try {
      final missing = await widget.chatCore.missingInternalWorkspaceFolders(
        chatId: chatId,
      );
      if (!mounted || widget.currentChatId != chatId) return;
      if (missing.isEmpty) {
        AppToastController.instance.show(
          context.l10n.workspaceBothInternalScopesExist,
        );
        return;
      }
      final shared = await showDialog<bool>(
        context: context,
        builder: (dialogContext) => SimpleDialog(
          title: Text(dialogContext.l10n.workspaceCreateInternal),
          children: [
            for (final shared in missing)
              SimpleDialogOption(
                onPressed: () => Navigator.of(dialogContext).pop(shared),
                child: Text(
                  shared
                      ? dialogContext.l10n.workspaceScopeShared
                      : dialogContext.l10n.workspaceScopeNonShared,
                ),
              ),
          ],
        ),
      );
      if (!mounted || widget.currentChatId != chatId || shared == null) return;
      await widget.chatCore.createAndMountWorkspaceFolder(
        chatId: chatId,
        shared: shared,
      );
      _refreshWorkspaceFolders(chatId);
    } catch (error) {
      if (mounted) AppToastController.instance.show(error.toString());
    }
  }

  /// Refreshes folder views only while their originating conversation is still selected.
  void _refreshWorkspaceFolders(String chatId) {
    if (!mounted || widget.currentChatId != chatId) {
      return;
    }
    if (widget.hasBoundWorkspace) {
      unawaited(_refreshWorkspaceOverviewMountedFolders());
    }
    setState(() => _filesListingRevision += 1);
    _replacePickerTabWithFilesTab();
  }

  /// Replaces the workspace picker tab with the workspace files tab.
  void _replacePickerTabWithFilesTab() {
    final targetIndex = _session.tabs.indexWhere(
      (tab) => tab.kind == WorkspaceTabKind.workspacePicker,
    );
    if (targetIndex < 0) {
      return;
    }
    final selectedTab = _session.tabs[_session.selectedIndex];
    final selectedWasTarget =
        selectedTab.kind == WorkspaceTabKind.workspacePicker;
    setState(() {
      _session.tabs.removeWhere(
        (tab) => tab.kind == WorkspaceTabKind.workspacePicker,
      );
      var filesIndex = _session.tabs.indexWhere(
        (tab) => tab.kind == WorkspaceTabKind.files,
      );
      if (filesIndex < 0) {
        _session.tabs.add(
          const WorkspaceTab(
            kind: WorkspaceTabKind.files,
            title: '',
            icon: Icons.folder_outlined,
          ),
        );
        filesIndex = _session.tabs.length - 1;
      }
      if (selectedWasTarget) {
        _session.selectedIndex = filesIndex;
        return;
      }
      final preservedIndex = _session.tabs.indexOf(selectedTab);
      _session.selectedIndex = preservedIndex >= 0
          ? preservedIndex
          : _session.selectedIndex.clamp(0, _session.tabs.length - 1).toInt();
    });
  }

  /// Builds a stable workspace tab identity for diffing tab lists.
  String _tabIdentity(WorkspaceTab tab) {
    switch (tab.kind) {
      case WorkspaceTabKind.home:
        return 'home';
      case WorkspaceTabKind.workspacePicker:
        return 'workspacePicker';
      case WorkspaceTabKind.files:
        return 'files';
      case WorkspaceTabKind.terminal:
        final sessionId = tab.terminalSessionId;
        return 'terminal-${tab.owner?.nodeId}:${sessionId != null && sessionId.isNotEmpty ? sessionId : tab.identityToken}';
      case WorkspaceTabKind.browser:
        final sessionId = tab.browserSessionId;
        return 'browser-${tab.owner?.nodeId}:${sessionId != null && sessionId.isNotEmpty ? sessionId : tab.identityToken}';
      case WorkspaceTabKind.deviceSurface:
        return tab.identityToken;
      case WorkspaceTabKind.webVisit:
        final requestId = tab.webVisitRequest?.requestId;
        return 'webVisit-${requestId != null && requestId.isNotEmpty ? requestId : tab.identityToken}';
      case WorkspaceTabKind.filePreview:
        final path = tab.absolutePath ?? tab.filePath;
        return 'filePreview-${path != null && path.isNotEmpty ? path : tab.identityToken}';
      case WorkspaceTabKind.plugin:
        if (tab.pluginPresentation != null) {
          return 'plugin-page-${tab.identityToken}';
        }
        final pluginId = tab.pluginEntryId ?? tab.pluginUiModuleId;
        return 'plugin-${pluginId != null && pluginId.isNotEmpty ? pluginId : tab.identityToken}';
    }
  }

  /// Closes a snapshot sequentially, stopping when a save prompt is cancelled.
  Future<void> _closeTabs(List<WorkspaceTab> targets) async {
    for (final tab in targets) {
      if (!mounted) return;
      final paneIndex = _session.secondaryTabs.contains(tab) ? 1 : 0;
      final index = _tabsForPane(paneIndex).indexOf(tab);
      if (index < 0 || !tab.closable) continue;
      await _closeTab(index, paneIndex: paneIndex);
      if (!mounted || _containsWorkspaceTab(tab)) return;
    }
  }

  /// Confirms unsaved changes before closing a tab from its physical pane.
  Future<void> _closeTab(int index, {int paneIndex = 0}) async {
    final tabs = _tabsForPane(paneIndex);
    if (index < 0 || index >= tabs.length) {
      return;
    }
    final tab = tabs[index];
    if (!tab.closable && tab.pluginEntryId == null) {
      return;
    }
    if (_session.dirtyPluginFiles.contains(tab)) {
      if (!await _confirmDiscardPluginFile() || !mounted) return;
    }
    final document = tab.textDocument;
    if (document != null && (document.isDirty || document.isSaving)) {
      final confirmed = await confirmWorkspaceTextClose(
        context,
        document: document,
        write: (text) => widget.onWriteWorkspaceFileBytes(
          tab.filePath!,
          Uint8List.fromList(utf8.encode(text)),
        ),
      );
      if (!mounted || !confirmed) return;
    }
    // Tab positions can change while the close dialog is open.
    final currentIndex = tabs.indexOf(tab);
    if (currentIndex < 0) return;
    setState(() {
      final selectedIndex = _selectedIndexForPane(paneIndex);
      _session.dirtyPluginFiles.remove(tab);
      tabs.removeAt(currentIndex);
      if (selectedIndex == currentIndex) {
        _setSelectedIndexForPane(paneIndex, currentIndex - 1);
      } else if (selectedIndex > currentIndex) {
        _setSelectedIndexForPane(paneIndex, selectedIndex - 1);
      }
      _collapseEmptyPane();
    });
    if (tab.kind == WorkspaceTabKind.plugin) {
      final entryId = tab.pluginEntryId;
      final controller = widget.sidebarDockController;
      if (entryId != null && controller != null) {
        controller.move(
          entryId,
          location: SidebarDockLocation.primary,
          insertionIndex: controller.primaryEntries.length,
        );
      }
    }
    if (tab.kind == WorkspaceTabKind.webVisit) {
      final request = tab.webVisitRequest;
      if (request != null) {
        _webVisitSessionRegistry.cancel(request.requestId);
      }
    }
  }

  /// Selects a tab after a content widget requests activation.
  /// Closes a tab after its content widget requests closure.
  void _closeWorkspaceTab(WorkspaceTab tab, {int paneIndex = 0}) {
    final tabs = _tabsForPane(paneIndex);
    final index = tabs.indexOf(tab);
    if (index < 0) {
      return;
    }
    unawaited(_closeTab(index, paneIndex: paneIndex));
  }

  /// Removes the presentation of a completed runtime visit from its current pane.
  void _finishWebVisitTab(WorkspaceTab tab) {
    final paneIndex = _session.secondaryTabs.contains(tab) ? 1 : 0;
    final tabs = _tabsForPane(paneIndex);
    final index = tabs.indexOf(tab);
    if (index >= 0) {
      setState(() {
        final selectedIndex = _selectedIndexForPane(paneIndex);
        tabs.removeAt(index);
        if (selectedIndex == index) {
          _setSelectedIndexForPane(paneIndex, index - 1);
        } else if (selectedIndex > index) {
          _setSelectedIndexForPane(paneIndex, selectedIndex - 1);
        }
        _collapseEmptyPane();
      });
    }
  }

  /// Closes the host PTY after removed terminal widgets dispose listeners.
  Future<void> _closeManualTerminalSession(
    String sessionId, {
    WorkspaceArtifactOwner? owner,
  }) async {
    await WidgetsBinding.instance.endOfFrame;
    await WorkspaceTerminalSessions(
      targetNodeId: owner?.nodeId,
    ).closePtySession(sessionId);
    if (owner != null && !owner.isLocal) {
      _remoteTerminalEntries.remove((owner.nodeId, sessionId));
      if (mounted) _updateTerminalSessionEntries(_terminalSessionEntries);
    }
  }

  /// Shares file preview navigation with Markdown links in the chat pane.
  Future<void> _openFileTab(WorkspaceFileEntry entry) => _session.openFile(
    path: entry.path,
    relativePath: entry.relativePath,
    inspect: () => WorkspaceFileAccess.inspect(_coreClients, entry.path),
    readText: widget.onReadWorkspaceTextFile,
    resolveOpeners: () => _fileOpeners(entry.path, entry.relativePath),
  );

  Future<List<PluginWorkspacePresentation>> _fileOpeners(
    String path,
    String relativePath,
  ) => PluginWorkspacePresentation.forFile(
    clients: _coreClients,
    path: path,
    relativePath: relativePath,
    language: Localizations.localeOf(context).languageCode,
    chatId: widget.currentChatId,
  );

  /// Offers built-in editing, previews, and plugin openers beside the trigger.
  Future<void> _chooseFileOpener(WorkspaceTab tab, [Offset? position]) async {
    final path = tab.filePath;
    if (path == null) return;
    final chatId = widget.currentChatId;
    try {
      final address = tab.absolutePath!;
      final access = await WorkspaceFileAccess.inspect(_coreClients, address);
      if (!mounted || chatId != widget.currentChatId) return;
      final openers = WorkspaceFileOpener.forFile(
        address,
        await _fileOpeners(address, path),
        access.size,
      );
      if (!mounted ||
          !_containsWorkspaceTab(tab) ||
          chatId != widget.currentChatId) {
        return;
      }
      if (openers.isEmpty) return;
      final current = tab.fileOpener?.identity;
      final anchor = context.findRenderObject()! as RenderBox;
      final selected = await WorkspaceFileOpener.showMenu(
        context,
        openers: openers,
        selectedIdentity: current,
        position:
            position ?? anchor.localToGlobal(Offset(anchor.size.width, 38)),
      );
      if (!mounted ||
          selected == null ||
          chatId != widget.currentChatId ||
          !_containsWorkspaceTab(tab)) {
        return;
      }
      final previous = tab.fileAccess;
      final unchanged =
          previous != null &&
          previous.size == access.size &&
          (previous.download == null) == (access.download == null);
      if (selected.identity == current && unchanged) return;
      final opener = selected.plugin;
      if (_session.dirtyPluginFiles.contains(tab) &&
          (!await _confirmDiscardPluginFile() || !mounted)) {
        return;
      }
      var document = tab.textDocument;
      if (opener != null &&
          document != null &&
          (document.isDirty || document.isSaving)) {
        final confirmed = await confirmWorkspaceTextClose(
          context,
          document: document,
          write: (text) => widget.onWriteWorkspaceFileBytes(
            path,
            Uint8List.fromList(utf8.encode(text)),
          ),
        );
        if (!confirmed) return;
      }
      if (opener != null) document = null;
      if (opener == null &&
          workspaceFileKindSupportsText(selected.kind) &&
          document == null) {
        document = WorkspaceTextDocument(
          await widget.onReadWorkspaceTextFile(path),
        );
      }
      if (!mounted || chatId != widget.currentChatId) return;
      final pane = _session.secondaryTabs.contains(tab) ? 1 : 0;
      final tabs = _tabsForPane(pane);
      final index = tabs.indexOf(tab);
      if (index < 0) return;
      setState(() {
        _session.dirtyPluginFiles.remove(tab);
        tabs[index] = tab.withFileOpener(
          selected,
          document,
          access: unchanged ? previous : access,
        );
        _setSelectedIndexForPane(pane, index);
      });
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.maybeOf(
          context,
        )?.showSnackBar(SnackBar(content: Text('$error')));
      }
    }
  }

  Future<bool> _confirmDiscardPluginFile() async {
    final l10n = context.l10n;
    return await showDialog<bool>(
          context: context,
          builder: (dialogContext) => AlertDialog(
            title: Text(l10n.workspaceUnsavedChangesTitle),
            content: Text(l10n.workspacePluginUnsavedChanges),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(dialogContext, false),
                child: Text(l10n.cancel),
              ),
              TextButton(
                onPressed: () => Navigator.pop(dialogContext, true),
                child: Text(l10n.workspaceDiscardChanges),
              ),
            ],
          ),
        ) ??
        false;
  }
}

enum _WorkspaceDropZone { center, left, right, top, bottom }

/// Renders and handles the draggable divider between workspace panes.
class _WorkspacePaneDivider extends StatelessWidget {
  const _WorkspacePaneDivider({
    required this.axis,
    required this.extent,
    required this.onDelta,
  });

  final WorkspaceSplitAxis axis;
  final double extent;
  final void Function(double delta, double extent) onDelta;

  /// Builds a resize handle with the cursor matching its orientation.
  @override
  Widget build(BuildContext context) {
    final vertical = axis == WorkspaceSplitAxis.vertical;
    final color = Theme.of(context).colorScheme.outlineVariant;
    return MouseRegion(
      cursor: vertical
          ? SystemMouseCursors.resizeColumn
          : SystemMouseCursors.resizeRow,
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onHorizontalDragUpdate: vertical
            ? (details) => onDelta(details.delta.dx, extent)
            : null,
        onVerticalDragUpdate: vertical
            ? null
            : (details) => onDelta(details.delta.dy, extent),
        child: SizedBox(
          width: vertical ? 9 : double.infinity,
          height: vertical ? double.infinity : 9,
          child: Center(
            child: DecoratedBox(
              decoration: BoxDecoration(color: color.withValues(alpha: 0.7)),
              child: SizedBox(
                width: vertical ? 1 : double.infinity,
                height: vertical ? double.infinity : 1,
              ),
            ),
          ),
        ),
      ),
    );
  }
}
