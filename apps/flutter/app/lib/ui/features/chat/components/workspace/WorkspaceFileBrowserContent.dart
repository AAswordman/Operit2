// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

import 'package:operit2/core/bridge/ProxyCoreRuntimeBridge.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart'
    show WorkspaceSyncUsage;
import 'package:operit2/l10n/AppLocalization.dart';
import 'WorkspaceSyncBar.dart';
import '../../viewmodel/WorkspaceFileModels.dart';
import 'WorkspacePathBar.dart';
import 'WorkspaceFileIcon.dart';
import 'WorkspaceFileTree.dart';
import 'WorkspaceFileRenameDialog.dart';

class WorkspaceFileBrowserContent extends StatefulWidget {
  const WorkspaceFileBrowserContent({
    super.key,
    required this.rootLabel,
    required this.rootRelativePath,
    required this.onListWorkspaceFiles,
    required this.onOpenFile,
    this.onOpenWorkspaceFile,
    this.initiallyExpandedPath = '',
    this.listingRevision = 0,
    this.fileChanges,
    this.onWatchDirectory,
    this.rootLabelRelativePath = '',
    this.protectWorkspaceRoots = false,
    this.clients = const GeneratedCoreProxyClients(ProxyCoreRuntimeBridge()),
    this.onMutateWorkspaceFile,
    this.fileClipboard,
    this.onSelectCurrentDirectory,
  });

  final String initiallyExpandedPath;
  final int listingRevision;
  final ValueListenable<int>? fileChanges;
  final Stream<int> Function(String path)? onWatchDirectory;
  final WorkspaceFileMutation? onMutateWorkspaceFile;
  final WorkspaceFileClipboard? fileClipboard;
  final bool protectWorkspaceRoots;
  final GeneratedCoreProxyClients clients;
  final String rootLabel;
  final String rootRelativePath;
  final String rootLabelRelativePath;
  final Future<List<WorkspaceFileEntry>> Function(String path)
  onListWorkspaceFiles;
  final Future<void> Function(WorkspaceFileEntry entry) onOpenFile;
  final Future<void> Function(String path)? onOpenWorkspaceFile;
  final Future<void> Function(String path)? onSelectCurrentDirectory;

  @override
  State<WorkspaceFileBrowserContent> createState() =>
      _WorkspaceFileBrowserContentState();
}

class _WorkspaceFileBrowserContentState
    extends State<WorkspaceFileBrowserContent> {
  StreamSubscription<int>? _directoryChanges;
  String? _watchedPath;
  late String _currentPath;
  final List<String> _history = <String>[];
  final ScrollController _scrollController = ScrollController();
  final TextEditingController _pathController = TextEditingController();
  bool _editingPath = false;
  // Freeze navigation so a pending bind and its errors stay on the selected path.
  bool _selectingCurrentDirectory = false;
  String? _selectionError;
  String? _pathError;
  Future<List<WorkspaceFileEntry>>? _entriesFuture;
  Future<(WorkspaceFileEntry, WorkspaceSyncUsage?)?>? _syncInfo;

  @override
  void initState() {
    super.initState();
    _currentPath = widget.rootRelativePath;
    _loadCurrentPath();
    widget.fileChanges?.addListener(_filesChanged);
  }

  @override
  void dispose() {
    widget.fileChanges?.removeListener(_filesChanged);
    unawaited(_directoryChanges?.cancel());
    _scrollController.dispose();
    _pathController.dispose();
    super.dispose();
  }

  @override
  void didUpdateWidget(WorkspaceFileBrowserContent oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.fileChanges != widget.fileChanges) {
      oldWidget.fileChanges?.removeListener(_filesChanged);
      widget.fileChanges?.addListener(_filesChanged);
    }
    if (oldWidget.onWatchDirectory != widget.onWatchDirectory ||
        (oldWidget.onSelectCurrentDirectory == null) !=
            (widget.onSelectCurrentDirectory == null)) {
      _watchedPath = null;
      _watchCurrentDirectory();
    }
    if (oldWidget.rootLabel != widget.rootLabel ||
        oldWidget.rootLabelRelativePath != widget.rootLabelRelativePath ||
        oldWidget.rootRelativePath != widget.rootRelativePath ||
        oldWidget.initiallyExpandedPath != widget.initiallyExpandedPath ||
        oldWidget.protectWorkspaceRoots != widget.protectWorkspaceRoots) {
      _history.clear();
      _currentPath = widget.rootRelativePath;
      _pathError = null;
      _loadCurrentPath();
    } else if (oldWidget.listingRevision != widget.listingRevision) {
      _loadCurrentPath();
    }
  }

  /// Bounds directory-selection diagnostics by the actual panel viewport.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final l10n = context.l10n;
    return LayoutBuilder(
      builder: (context, constraints) => Column(
        children: <Widget>[
          if (widget.protectWorkspaceRoots)
            FutureBuilder<(WorkspaceFileEntry, WorkspaceSyncUsage?)?>(
              key: ValueKey((_currentPath, widget.initiallyExpandedPath)),
              future: _syncInfo,
              builder: (context, snapshot) {
                if (snapshot.hasError) {
                  return ListTile(
                    dense: true,
                    leading: Icon(
                      Icons.warning_amber_rounded,
                      color: theme.colorScheme.error,
                    ),
                    title: Text(
                      snapshot.error.toString(),
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                    ),
                    trailing: IconButton(
                      tooltip: l10n.retry,
                      icon: const Icon(Icons.refresh),
                      onPressed: _filesChanged,
                    ),
                  );
                }
                final info = snapshot.data;
                if (info == null) return const SizedBox.shrink();
                final (root, usage) = info;
                if (usage == null) {
                  return ListTile(
                    dense: true,
                    tileColor: theme.colorScheme.errorContainer,
                    leading: const Icon(Icons.warning_amber_rounded),
                    title: Text(l10n.workspaceSyncPolicyWarning(root.name)),
                  );
                }
                return WorkspaceSyncBar(
                  usage: usage,
                  folder: root.name,
                  onSave: (policy) async {
                    await widget.clients.application
                        .workspaceService()
                        .saveWorkspaceSyncPolicy(
                          path: root.path,
                          policy: policy,
                        );
                    _filesChanged();
                  },
                );
              },
            ),
          WorkspacePathBar.editable(
            path: _displayPath(),
            controller: _pathController,
            isEditing: _editingPath && !_selectingCurrentDirectory,
            leading: WorkspacePathIconButton(
              tooltip: l10n.back,
              onPressed: _history.isEmpty || _selectingCurrentDirectory
                  ? null
                  : _openPreviousPath,
              icon: Icons.arrow_back,
            ),
            onRefresh: _selectingCurrentDirectory
                ? null
                : () => setState(_loadCurrentPath),
            onEditToggle: _selectingCurrentDirectory ? null : _startEditingPath,
            onSubmitted: _selectingCurrentDirectory ? null : _submitEditedPath,
          ),
          if (_directorySelectionEnabled &&
              widget.onMutateWorkspaceFile != null)
            Align(
              alignment: Alignment.centerRight,
              child: TextButton.icon(
                onPressed: _selectingCurrentDirectory
                    ? null
                    : () => _editBindingDirectory(),
                icon: const Icon(Icons.create_new_folder_outlined, size: 18),
                label: Text(l10n.workspaceNewFolder),
              ),
            ),
          if (_pathError != null)
            Align(
              alignment: Alignment.centerLeft,
              child: Padding(
                padding: const EdgeInsets.fromLTRB(12, 6, 12, 0),
                child: Text(
                  _pathError!,
                  style: Theme.of(context).textTheme.bodySmall?.copyWith(
                    color: Theme.of(context).colorScheme.error,
                  ),
                ),
              ),
            ),
          Expanded(
            child: !_directorySelectionEnabled
                ? WorkspaceFileTree(
                    key: ValueKey(_currentPath),
                    rootPath: _currentPath,
                    initiallyExpandedPath: widget.initiallyExpandedPath,
                    rootLabel: _displayPath(),
                    rootEntries: _entriesFuture!,
                    onListDirectory: _listTreeDirectory,
                    onOpenFile: widget.onOpenFile,
                    onOpenWorkspaceFile: widget.onOpenWorkspaceFile,
                    onMutate: widget.onMutateWorkspaceFile,
                    clipboard: widget.fileClipboard,
                    protectWorkspaceRoots: widget.protectWorkspaceRoots,
                    onFilesChanged: () => setState(_loadCurrentPath),
                  )
                : FutureBuilder<List<WorkspaceFileEntry>>(
                    future: _entriesFuture,
                    builder: (context, snapshot) {
                      if (snapshot.connectionState != ConnectionState.done &&
                          !snapshot.hasData) {
                        return const Center(child: CircularProgressIndicator());
                      }
                      if (snapshot.hasError) {
                        return _WorkspaceFileMessage(
                          icon: Icons.error_outline,
                          message: snapshot.error.toString(),
                        );
                      }
                      final entries =
                          snapshot.data ?? const <WorkspaceFileEntry>[];
                      if (entries.isEmpty) {
                        return _WorkspaceFileMessage(
                          icon: Icons.folder_off_outlined,
                          message: l10n.emptyFolder,
                        );
                      }
                      return ScrollConfiguration(
                        behavior: ScrollConfiguration.of(context).copyWith(
                          dragDevices: const <PointerDeviceKind>{
                            PointerDeviceKind.touch,
                            PointerDeviceKind.mouse,
                            PointerDeviceKind.trackpad,
                            PointerDeviceKind.stylus,
                          },
                        ),
                        child: Scrollbar(
                          controller: _scrollController,
                          thumbVisibility: true,
                          child: ListView.builder(
                            controller: _scrollController,
                            primary: false,
                            padding: EdgeInsets.zero,
                            physics: const AlwaysScrollableScrollPhysics(),
                            itemCount: entries.length,
                            itemBuilder: (context, index) {
                              final entry = entries[index];
                              return ListTile(
                                dense: true,
                                visualDensity: VisualDensity.compact,
                                minTileHeight: 36,
                                minLeadingWidth: 16,
                                horizontalTitleGap: 8,
                                contentPadding: const EdgeInsets.symmetric(
                                  horizontal: 14,
                                ),
                                leading: entry.isDirectory
                                    ? const Icon(
                                        Icons.folder,
                                        size: 17,
                                        color: Color(0xFFD4AD6A),
                                      )
                                    : buildWorkspaceFileIcon(
                                        entry.name,
                                        size: 16,
                                      ),
                                title: Text(
                                  entry.name,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: theme.textTheme.bodySmall?.copyWith(
                                    fontSize: 13,
                                  ),
                                ),
                                trailing: entry.isDirectory
                                    ? Row(
                                        mainAxisSize: MainAxisSize.min,
                                        children: [
                                          if (widget.onMutateWorkspaceFile !=
                                              null)
                                            IconButton(
                                              tooltip: l10n.workspaceFileRename,
                                              icon: const Icon(
                                                Icons.edit_outlined,
                                                size: 17,
                                              ),
                                              onPressed:
                                                  _selectingCurrentDirectory
                                                  ? null
                                                  : () => _editBindingDirectory(
                                                      entry,
                                                    ),
                                            ),
                                          const Icon(
                                            Icons.chevron_right,
                                            size: 16,
                                          ),
                                        ],
                                      )
                                    : null,
                                onTap:
                                    entry.isDirectory &&
                                        !_selectingCurrentDirectory
                                    ? () => _openDirectory(entry.relativePath)
                                    : null,
                              );
                            },
                          ),
                        ),
                      );
                    },
                  ),
          ),
          if (_directorySelectionEnabled)
            ConstrainedBox(
              constraints: BoxConstraints(maxHeight: constraints.maxHeight / 2),
              child: _buildDirectorySelectionBar(context),
            ),
        ],
      ),
    );
  }

  bool get _directorySelectionEnabled =>
      widget.onSelectCurrentDirectory != null;

  /// Refreshes the current location while retaining its path, scroll and expanded branches.
  void _filesChanged() {
    if (mounted) setState(_loadCurrentPath);
  }

  /// Replaces the binding directory subscription when navigation changes its exact address.
  void _watchCurrentDirectory() {
    final watch = widget.onWatchDirectory;
    if (!_directorySelectionEnabled || watch == null) {
      unawaited(_directoryChanges?.cancel());
      _directoryChanges = null;
      _watchedPath = null;
      return;
    }
    if (_watchedPath == _currentPath) return;
    unawaited(_directoryChanges?.cancel());
    final path = _currentPath;
    _watchedPath = path;
    _directoryChanges = watch(path)
        .skip(1)
        .listen(
          (_) {
            if (mounted && _currentPath == path) _filesChanged();
          },
          onError: (Object error, StackTrace stack) {
            if (mounted && _currentPath == path) {
              setState(() => _selectionError = error.toString());
            }
          },
        );
  }

  /// Requests entries for the current path only after validating its namespace.
  void _loadCurrentPath() {
    _watchCurrentDirectory();
    final entries = Future<List<WorkspaceFileEntry>>.sync(() {
      if (!_directorySelectionEnabled &&
          !_isWorkspaceRelativePath(_currentPath)) {
        throw StateError(
          context.l10n.uiWorkspaceFileBrowserContentLoadCurrentPath,
        );
      }
      return widget.onListWorkspaceFiles(_currentPath);
    });
    // A refresh can fail before the next frame attaches the tree/FutureBuilder,
    // or be replaced before it is rendered. Observe errors immediately while
    // keeping the original result available to the listing's error and retry UI.
    entries.ignore();
    _entriesFuture = entries;
    if (widget.protectWorkspaceRoots) {
      final roots = _currentPath.isEmpty
          ? entries
          : widget.onListWorkspaceFiles('');
      final path = _currentPath.isEmpty
          ? widget.initiallyExpandedPath
          : _currentPath;
      _syncInfo = _loadSyncInfo(roots, path)..ignore();
    }
  }

  /// Resolves the selected managed root once per file listing, including nested paths.
  Future<(WorkspaceFileEntry, WorkspaceSyncUsage?)?> _loadSyncInfo(
    Future<List<WorkspaceFileEntry>> roots,
    String path,
  ) async {
    final folders = await roots;
    final root = folders
        .where(
          (entry) => path.isEmpty
              ? entry.syncPolicyValid == false
              : path == entry.relativePath ||
                    path.startsWith('${entry.relativePath}/'),
        )
        .firstOrNull;
    if (root == null || root.syncPolicyValid == null) return null;
    if (!root.syncPolicyValid!) return (root, null);
    final usage = await widget.clients.application
        .workspaceService()
        .workspaceSyncUsage(path: root.path);
    return (root, usage);
  }

  Future<List<WorkspaceFileEntry>> _listTreeDirectory(String path) {
    if (!_isWorkspaceRelativePath(path)) {
      return Future.error(
        StateError(context.l10n.uiWorkspaceFileBrowserContentLoadCurrentPath),
      );
    }
    return widget.onListWorkspaceFiles(path);
  }

  /// Opens a directory returned by the active workspace listing service.
  void _openDirectory(String path) {
    if (_selectingCurrentDirectory) {
      return;
    }
    if (!_directorySelectionEnabled && !_isWorkspaceRelativePath(path)) {
      setState(() {
        _pathError = context.l10n.uiWorkspaceFileBrowserContentLoadCurrentPath;
      });
      return;
    }
    setState(() {
      _history.add(_currentPath);
      _currentPath = path;
      _selectionError = null;
      _pathError = null;
      _loadCurrentPath();
    });
  }

  /// Restores the previous valid workspace-relative directory.
  void _openPreviousPath() {
    if (_selectingCurrentDirectory) {
      return;
    }
    setState(() {
      _currentPath = _history.removeLast();
      _editingPath = false;
      _selectionError = null;
      _pathError = null;
      _loadCurrentPath();
    });
  }

  /// Starts editing the displayed workspace path.
  void _startEditingPath() {
    if (_selectingCurrentDirectory) {
      return;
    }
    setState(() {
      _pathController.text = _displayPath();
      _pathController.selection = TextSelection.collapsed(
        offset: _pathController.text.length,
      );
      _editingPath = true;
    });
  }

  /// Converts and submits a displayed path within the current workspace root.
  void _submitEditedPath(String value) {
    if (_selectingCurrentDirectory) {
      return;
    }
    final normalizedPath = _relativePathFromDisplay(value);
    if (normalizedPath == null) {
      setState(() {
        _editingPath = false;
        _pathError = context.l10n.uiWorkspaceFileBrowserContentSubmitEditedPath;
      });
      return;
    }
    setState(() {
      _history.add(_currentPath);
      _currentPath = normalizedPath;
      _editingPath = false;
      _selectionError = null;
      _pathError = null;
      _loadCurrentPath();
    });
  }

  /// Builds the user-facing path while keeping API paths relative.
  String _displayPath() {
    if (_directorySelectionEnabled) {
      return _currentPath;
    }
    if (_currentPath.isEmpty) {
      return widget.rootLabel;
    }
    final anchor = widget.rootLabelRelativePath;
    if (_currentPath == anchor) return widget.rootLabel;
    final suffix = anchor.isEmpty
        ? _currentPath
        : _currentPath.substring(anchor.length + 1);
    return '${widget.rootLabel}/$suffix';
  }

  /// Converts a displayed workspace path into its relative API path.
  String? _relativePathFromDisplay(String value) {
    final normalizedValue = value.trim().replaceAll('\\', '/');
    if (_directorySelectionEnabled) {
      return normalizedValue;
    }
    final normalizedRoot = widget.rootLabel
        .trim()
        .replaceAll('\\', '/')
        .replaceFirst(RegExp(r'/+$'), '');
    if (normalizedValue == normalizedRoot) {
      return widget.rootLabelRelativePath;
    }
    if (normalizedValue.startsWith('$normalizedRoot/')) {
      final relativePath = normalizedValue.substring(normalizedRoot.length + 1);
      if (!_isWorkspaceRelativePath(relativePath)) return null;
      final anchor = widget.rootLabelRelativePath;
      return anchor.isEmpty ? relativePath : '$anchor/$relativePath';
    }
    return null;
  }

  /// Validates that a file-browser path stays in the workspace-relative namespace.
  bool _isWorkspaceRelativePath(String path) {
    final normalizedPath = path.trim().replaceAll('\\', '/');
    if (normalizedPath.isEmpty || normalizedPath.startsWith('/')) {
      return normalizedPath.isEmpty;
    }
    final segments = normalizedPath.split('/');
    return segments.every(
      (segment) => segment.isNotEmpty && segment != '.' && segment != '..',
    );
  }

  /// Keeps selection actions visible while long errors scroll within the footer.
  Widget _buildDirectorySelectionBar(BuildContext context) {
    final theme = Theme.of(context);
    final l10n = context.l10n;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: theme.colorScheme.surface,
        border: Border(
          top: BorderSide(color: theme.colorScheme.outlineVariant),
        ),
      ),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(12, 10, 12, 10),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: <Widget>[
            Text(
              _displayPath(),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.bodySmall?.copyWith(
                color: theme.colorScheme.onSurfaceVariant,
              ),
            ),
            const SizedBox(height: 8),
            FilledButton.icon(
              onPressed: _selectingCurrentDirectory
                  ? null
                  : _selectCurrentDirectory,
              icon: _selectingCurrentDirectory
                  ? const SizedBox(
                      width: 16,
                      height: 16,
                      child: CircularProgressIndicator(strokeWidth: 2),
                    )
                  : const Icon(Icons.check),
              label: Text(l10n.workspaceMountFolder),
            ),
            if (_selectionError != null) ...<Widget>[
              const SizedBox(height: 6),
              Flexible(
                child: SingleChildScrollView(
                  child: Text(
                    _selectionError!,
                    style: theme.textTheme.bodySmall?.copyWith(
                      color: theme.colorScheme.error,
                    ),
                  ),
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }

  /// Creates or renames a folder in the storage-location picker and refreshes its listing.
  Future<void> _editBindingDirectory([WorkspaceFileEntry? entry]) async {
    final path = _currentPath;
    final name = await showDialog<String>(
      context: context,
      useRootNavigator: false,
      builder: (_) => WorkspaceFileRenameDialog(
        entry:
            entry ??
            WorkspaceFileEntry(
              name: '',
              path: '',
              relativePath: '',
              isDirectory: true,
              size: 0,
              lastModified: '',
              syncPolicyValid: null,
            ),
        title: entry == null ? context.l10n.workspaceNewFolder : null,
      ),
    );
    if (!mounted || name == null || path != _currentPath) return;
    final destination = '${path.replaceFirst(RegExp(r'/+$'), '')}/$name';
    setState(() {
      _selectingCurrentDirectory = true;
      _selectionError = null;
    });
    try {
      await widget.onMutateWorkspaceFile!(
        entry == null
            ? WorkspaceFileOperation.createDirectory
            : WorkspaceFileOperation.move,
        entry == null ? destination : entry.relativePath,
        entry == null ? null : destination,
      );
      if (mounted && path == _currentPath) setState(_loadCurrentPath);
    } catch (error) {
      if (mounted) setState(() => _selectionError = error.toString());
    } finally {
      if (mounted) setState(() => _selectingCurrentDirectory = false);
    }
  }

  /// Binds the selected directory while preserving visible errors.
  Future<void> _selectCurrentDirectory() async {
    final onSelect = widget.onSelectCurrentDirectory;
    if (onSelect == null || _selectingCurrentDirectory) {
      return;
    }
    setState(() {
      _selectingCurrentDirectory = true;
      _selectionError = null;
    });
    try {
      await onSelect(_currentPath);
    } catch (error, stackTrace) {
      debugPrint('Workspace directory selection failed: $error\n$stackTrace');
      if (!mounted) {
        return;
      }
      setState(() {
        _selectionError = error.toString();
      });
    } finally {
      if (mounted) {
        setState(() {
          _selectingCurrentDirectory = false;
        });
      }
    }
  }
}

class _WorkspaceFileMessage extends StatelessWidget {
  const _WorkspaceFileMessage({required this.icon, required this.message});

  final IconData icon;
  final String message;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(24),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            Icon(icon, size: 36, color: theme.colorScheme.onSurfaceVariant),
            const SizedBox(height: 10),
            Text(
              message,
              textAlign: TextAlign.center,
              style: theme.textTheme.bodyMedium?.copyWith(
                color: theme.colorScheme.onSurfaceVariant,
              ),
            ),
          ],
        ),
      ),
    );
  }
}
