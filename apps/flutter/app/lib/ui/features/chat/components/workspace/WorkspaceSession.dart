// ignore_for_file: file_names

import 'package:flutter/material.dart';

import 'WorkspaceTabModels.dart';
import 'WorkspaceFileOpener.dart';
import 'WorkspaceFileAccess.dart';
import 'file_preview/WorkspaceTextDocument.dart';
import '../../../../common/contributions/PluginWorkspacePresentation.dart';
import '../../../../common/icons/MaterialIconNameResolver.dart';

/// Describes the orientation of the two workspace panes.
enum WorkspaceSplitAxis { horizontal, vertical }

/// Keeps workspace navigation alive independently of mounted panel widgets.
class WorkspaceSession extends ChangeNotifier {
  /// Creates the main workspace with its permanent home tab selected.
  WorkspaceSession();

  /// Opens the side workspace when a turn review is requested.
  VoidCallback? onOpenRequested;

  /// Remembers visibility for this workspace without writing preferences.
  bool isOpen = false;

  /// Requests opening a new terminal session once the workspace panel is active.
  bool pendingTerminalOpen = false;

  final List<WorkspaceTab> tabs = <WorkspaceTab>[
    const WorkspaceTab(
      kind: WorkspaceTabKind.home,
      title: '',
      icon: Icons.home_outlined,
      closable: false,
    ),
  ];
  final List<WorkspaceTab> secondaryTabs = <WorkspaceTab>[];
  final Set<WorkspaceTab> dirtyPluginFiles = <WorkspaceTab>{};
  int selectedIndex = 0;
  int secondarySelectedIndex = 0;
  WorkspaceSplitAxis? splitAxis;
  double splitRatio = 0.5;
  bool secondaryPaneFirst = false;
  int tabIdentitySequence = 0;

  /// Checks both panes before disconnecting the folder backing a draft.
  bool hasUnsavedFolderEdits(String path) =>
      [...tabs, ...secondaryTabs].any((tab) {
        final file = tab.filePath;
        return (file == path || file?.startsWith('$path/') == true) &&
            (dirtyPluginFiles.contains(tab) ||
                tab.textDocument?.isDirty == true ||
                tab.textDocument?.isSaving == true);
      });

  /// Reveals the permanent home tab without closing file editors or drafts.
  void openHome() {
    selectedIndex = tabs.indexWhere((tab) => tab.kind == WorkspaceTabKind.home);
    isOpen = true;
    notifyListeners();
    onOpenRequested?.call();
  }

  /// Reuses file previews and their drafts across Markdown links and the file tree.
  Future<void> openFile({
    required String path,
    required String relativePath,
    required Future<WorkspaceFileAccess> Function() inspect,
    required Future<String> Function(String path) readText,
    Future<List<PluginWorkspacePresentation>> Function()? resolveOpeners,
  }) async {
    /// Activates an existing file tab or the same editor opened from a picker.
    bool activate([PluginWorkspacePresentation? editor]) {
      for (final pane in [tabs, secondaryTabs]) {
        final index = pane.indexWhere(
          (tab) =>
              (tab.kind == WorkspaceTabKind.filePreview &&
                  tab.absolutePath == path) ||
              (tab.kind == WorkspaceTabKind.plugin &&
                  editor?.matchesTab(tab.pluginPresentation) == true),
        );
        if (index < 0) continue;
        if (identical(pane, tabs)) {
          selectedIndex = index;
        } else {
          secondarySelectedIndex = index;
        }
        notifyListeners();
        return true;
      }
      return false;
    }

    if (activate()) return;
    final plugins = resolveOpeners == null
        ? <PluginWorkspacePresentation>[]
        : await resolveOpeners();
    final access = await inspect();
    final kind = workspacePreviewKindForPath(path);
    final selectedOpener = WorkspaceFileOpener.forFile(
      path,
      plugins,
      access.size,
    ).first;
    final document = workspaceFileKindSupportsText(selectedOpener.kind)
        ? WorkspaceTextDocument(await readText(relativePath))
        : null;
    // A second request may have opened this file while its contents loaded.
    if (activate(selectedOpener.plugin)) return;
    tabs.add(
      WorkspaceTab(
        kind: WorkspaceTabKind.filePreview,
        title: path.split('/').last,
        icon: workspacePreviewIconForKind(kind),
        filePath: relativePath,
        absolutePath: path,
        textDocument: document,
        previewKind: kind,
        fileOpener: selectedOpener,
        fileAccess: access,
      ),
    );
    selectedIndex = tabs.length - 1;
    notifyListeners();
  }

  /// Semantic conversation context forwarded opaquely to independently owned plugin pages.
  Map<String, Object?> _pluginHostState = const {};

  /// Exposes the latest opaque conversation context to all mounted plugin tabs.
  Map<String, Object?> get pluginHostState => _pluginHostState;

  /// Updates live plugin input independently of the navigation that opened a tab.
  set pluginHostState(Map<String, Object?> value) {
    _pluginHostState = Map<String, Object?>.unmodifiable(value);
    notifyListeners();
  }

  /// Opens or updates a plugin-owned page without duplicating a docked sidebar view.
  void openPluginPage(PluginWorkspacePresentation presentation) {
    final tab = WorkspaceTab(
      kind: WorkspaceTabKind.plugin,
      title: presentation.title,
      icon: presentation.icon == null
          ? Icons.extension_outlined
          : MaterialIconNameResolver.resolve(presentation.icon!),
      pluginPresentation: presentation,
      identityToken: presentation.identity,
    );
    final secondaryIndex = secondaryTabs.indexWhere(
      (item) => presentation.matchesTab(item.pluginPresentation),
    );
    if (secondaryIndex >= 0) {
      if (secondaryTabs[secondaryIndex].kind == WorkspaceTabKind.plugin) {
        secondaryTabs[secondaryIndex] = tab;
      }
      secondarySelectedIndex = secondaryIndex;
    } else {
      final index = tabs.indexWhere(
        (item) => presentation.matchesTab(item.pluginPresentation),
      );
      if (index >= 0) {
        if (tabs[index].kind == WorkspaceTabKind.plugin) tabs[index] = tab;
        selectedIndex = index;
      } else {
        tabs.add(tab);
        selectedIndex = tabs.length - 1;
      }
    }
    isOpen = true;
    notifyListeners();
    onOpenRequested?.call();
  }

  /// Opens the workspace panel and starts a terminal session tab.
  void requestOpenTerminal() {
    pendingTerminalOpen = true;
    isOpen = true;
    notifyListeners();
    onOpenRequested?.call();
  }
}
