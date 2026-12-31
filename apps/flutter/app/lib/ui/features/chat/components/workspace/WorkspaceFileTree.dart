// ignore_for_file: file_names

import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:operit_ui/operit_ui.dart'
    show OperitFontWeight, showOperitDialog;

import 'package:operit2/l10n/AppLocalization.dart';
import '../../../../common/components/M3LoadingIndicator.dart';
import '../../viewmodel/WorkspaceFileModels.dart';
import 'WorkspaceFileIcon.dart';
import 'WorkspaceFileRenameDialog.dart';
import '../../../../main/components/SidebarMoreMenu.dart';
import '../../../../common/components/M3LoadingIndicator.dart';

/// A lazily loaded explorer. Only visible rows are built and collapsed folders
/// keep their cached children until the user refreshes the listing.
class WorkspaceFileTree extends StatefulWidget {
  const WorkspaceFileTree({
    super.key,
    required this.rootPath,
    required this.rootLabel,
    required this.rootEntries,
    required this.onListDirectory,
    required this.onOpenFile,
    this.onOpenWorkspaceFile,
    this.initiallyExpandedPath = '',
    this.protectWorkspaceRoots = false,
    this.onMutate,
    this.clipboard,
    this.onFilesChanged,
  });

  final String initiallyExpandedPath;
  final WorkspaceFileMutation? onMutate;
  final WorkspaceFileClipboard? clipboard;
  final VoidCallback? onFilesChanged;
  final bool protectWorkspaceRoots;
  final String rootPath;
  final String rootLabel;
  final Future<List<WorkspaceFileEntry>> rootEntries;
  final Future<List<WorkspaceFileEntry>> Function(String) onListDirectory;
  final Future<void> Function(WorkspaceFileEntry) onOpenFile;
  final Future<void> Function(String path)? onOpenWorkspaceFile;

  @override
  State<WorkspaceFileTree> createState() => _WorkspaceFileTreeState();
}

class _WorkspaceFileTreeState extends State<WorkspaceFileTree> {
  final _children = <String, List<WorkspaceFileEntry>>{};
  final _expanded = <String>{};
  final _loading = <String>{};
  final _errors = <String, Object>{};
  final _scroll = ScrollController();
  final _focus = FocusNode();
  final _localClipboard = WorkspaceFileClipboard();
  bool _mutating = false;
  bool _openingExternally = false;
  bool _menuOpen = false;
  String? _selected;
  bool _rootExpanded = true;
  int _generation = 0;

  @override
  void initState() {
    super.initState();
    _clipboard.addListener(_clipboardChanged);
    if (widget.initiallyExpandedPath.isNotEmpty) {
      _selected = widget.initiallyExpandedPath;
      final parts = widget.initiallyExpandedPath.split('/');
      for (var i = 1; i <= parts.length; i++) {
        _expanded.add(parts.take(i).join('/'));
      }
    }
    _reload();
  }

  @override
  void didUpdateWidget(covariant WorkspaceFileTree oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.clipboard != widget.clipboard) {
      (oldWidget.clipboard ?? _localClipboard).removeListener(
        _clipboardChanged,
      );
      _clipboard.addListener(_clipboardChanged);
    }
    final rootChanged =
        oldWidget.rootPath != widget.rootPath ||
        oldWidget.rootLabel != widget.rootLabel;
    if (rootChanged) {
      _children.clear();
      _expanded.clear();
      _selected = null;
      _rootExpanded = true;
    }
    if (rootChanged || oldWidget.rootEntries != widget.rootEntries) _reload();
  }

  @override
  void dispose() {
    _clipboard.removeListener(_clipboardChanged);
    _localClipboard.dispose();
    _scroll.dispose();
    _focus.dispose();
    super.dispose();
  }

  /// Invalidates pending requests while retaining visible rows until their replacement arrives.
  void _reload() {
    _generation++;
    _loading.clear();
    _errors.clear();
    _load(widget.rootPath, source: widget.rootEntries);
  }

  Future<void> _load(
    String path, {
    Future<List<WorkspaceFileEntry>>? source,
  }) async {
    if (_loading.contains(path)) return;
    final generation = _generation;
    _loading.add(path);
    _errors.remove(path);
    try {
      final entries = await (source ?? widget.onListDirectory(path));
      if (!mounted || generation != _generation) return;
      final sorted = List<WorkspaceFileEntry>.of(entries)
        ..sort((a, b) {
          if (a.isDirectory != b.isDirectory) return a.isDirectory ? -1 : 1;
          final order = a.name.toLowerCase().compareTo(b.name.toLowerCase());
          return order == 0 ? a.name.compareTo(b.name) : order;
        });
      setState(() {
        _children[path] = sorted;
      });
      // Refresh expanded branches only once their parent has been confirmed to
      // still exist. Old requests cannot populate a newer refresh generation.
      for (final entry in sorted) {
        if (entry.isDirectory && _expanded.contains(entry.relativePath)) {
          await _load(entry.relativePath);
        }
      }
      if (mounted && generation == _generation) {
        setState(() => _loading.remove(path));
      }
    } catch (error) {
      if (!mounted || generation != _generation) return;
      setState(() {
        _loading.remove(path);
        _errors[path] = error;
      });
    }
  }

  List<_TreeRow> _visibleRows() {
    final rows = <_TreeRow>[];
    void visit(String path, int depth) {
      final entries = _children[path];
      if (_errors.containsKey(path) || entries == null || entries.isEmpty) {
        rows.add(_TreeRow.message(path, depth));
        return;
      }
      for (final entry in entries) {
        rows.add(_TreeRow.entry(entry, depth));
        if (entry.isDirectory && _expanded.contains(entry.relativePath)) {
          visit(entry.relativePath, depth + 1);
        }
      }
    }

    if (_rootExpanded) visit(widget.rootPath, 0);
    return rows;
  }

  /// Keeps metadata and read failures in the originating file tree.
  Future<void> _activate(WorkspaceFileEntry entry) async {
    _focus.requestFocus();
    setState(() => _selected = entry.relativePath);
    if (!entry.isDirectory) {
      final generation = _generation;
      try {
        await widget.onOpenFile(entry);
      } catch (error) {
        if (mounted && generation == _generation) _showError(error);
      }
      return;
    }
    _toggleDirectory(entry.relativePath);
  }

  void _toggleDirectory(String path) {
    setState(() {
      if (!_expanded.remove(path)) {
        _expanded.add(path);
        if (!_children.containsKey(path)) _load(path);
      }
    });
  }

  KeyEventResult _onKey(KeyEvent event, List<_TreeRow> rows, double rowHeight) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final key = event.logicalKey;
    final index = rows.indexWhere(
      (row) => row.entry != null && row.path == _selected,
    );
    final entry = index < 0 ? null : rows[index].entry;
    final keyboard = HardwareKeyboard.instance;
    if (widget.onMutate != null &&
        (keyboard.isControlPressed || keyboard.isMetaPressed) &&
        !keyboard.isAltPressed &&
        !keyboard.isShiftPressed &&
        (key == LogicalKeyboardKey.keyC ||
            key == LogicalKeyboardKey.keyX ||
            key == LogicalKeyboardKey.keyV)) {
      if (event is KeyDownEvent && !_mutating && !_menuOpen) {
        if (key == LogicalKeyboardKey.keyV) {
          _paste(
            entry == null
                ? widget.rootPath
                : entry.isDirectory
                ? entry.relativePath
                : _parentPath(entry.relativePath),
          );
        } else if (entry != null) {
          _copy(entry, cut: key == LogicalKeyboardKey.keyX);
        }
      }
      return KeyEventResult.handled;
    }
    var next = index;
    if (key == LogicalKeyboardKey.arrowDown ||
        key == LogicalKeyboardKey.arrowUp) {
      final step = key == LogicalKeyboardKey.arrowDown ? 1 : -1;
      next = index < 0 ? (step == 1 ? 0 : rows.length - 1) : index + step;
      while (next >= 0 && next < rows.length && rows[next].entry == null) {
        next += step;
      }
    } else if (entry != null &&
        (key == LogicalKeyboardKey.enter || key == LogicalKeyboardKey.space)) {
      _activate(entry);
    } else if (entry != null && key == LogicalKeyboardKey.arrowRight) {
      if (entry.isDirectory && !_expanded.contains(entry.relativePath)) {
        _toggleDirectory(entry.relativePath);
      } else if (entry.isDirectory) {
        next = index + 1;
      }
    } else if (entry != null && key == LogicalKeyboardKey.arrowLeft) {
      if (entry.isDirectory && _expanded.contains(entry.relativePath)) {
        _toggleDirectory(entry.relativePath);
      } else {
        for (var i = index - 1; i >= 0; i--) {
          if (rows[i].depth < rows[index].depth) {
            next = i;
            break;
          }
        }
      }
    } else {
      return KeyEventResult.ignored;
    }
    if (next >= 0 && next < rows.length && rows[next].entry != null) {
      setState(() => _selected = rows[next].path);
      if (_scroll.hasClients) {
        final top = next * rowHeight;
        final bottom = top + rowHeight;
        final position = _scroll.position;
        if (top < position.pixels ||
            bottom > position.pixels + position.viewportDimension) {
          _scroll.jumpTo(
            (top < position.pixels ? top : bottom - position.viewportDimension)
                .clamp(0.0, position.maxScrollExtent),
          );
        }
      }
    }
    return KeyEventResult.handled;
  }

  WorkspaceFileClipboard get _clipboard => widget.clipboard ?? _localClipboard;

  void _clipboardChanged() {
    if (mounted) setState(() {});
  }

  String _parentPath(String path) {
    final slash = path.lastIndexOf('/');
    return slash < 0 ? '' : path.substring(0, slash);
  }

  String _joinPath(String parent, String name) =>
      parent.isEmpty ? name : '$parent/$name';

  /// Shares copy and cut between the context menu and keyboard shortcuts.
  Future<void> _copy(WorkspaceFileEntry entry, {required bool cut}) async {
    if (cut &&
        widget.protectWorkspaceRoots &&
        !entry.relativePath.contains('/'))
      return;
    setState(() => _mutating = true);
    try {
      await _clipboard.copy(entry, cut: cut);
    } catch (error) {
      if (mounted) _showError(error);
    } finally {
      if (mounted) setState(() => _mutating = false);
    }
  }

  /// Applies workspace root and subtree rules to both paste entry points.
  bool _canPaste(String directory, {required bool external}) {
    final value = _clipboard.value;
    if (widget.protectWorkspaceRoots && directory.isEmpty) {
      return false;
    }
    if (value == null) return external && _clipboard.importFiles != null;
    final source = value.entry.relativePath;
    if (value.cut && _parentPath(source) == directory) return false;
    return !value.entry.isDirectory ||
        (directory != source && !directory.startsWith('$source/'));
  }

  /// Exposes file presentation independently from permission to mutate entries.
  bool _hasActionsFor(WorkspaceFileEntry? entry) =>
      widget.onMutate != null ||
      (entry != null &&
          !entry.isDirectory &&
          widget.onOpenWorkspaceFile != null);

  /// Presents file and mutation actions for touch and pointer context menus.
  Future<void> _showActions(
    Offset position, {
    WorkspaceFileEntry? entry,
    required String directory,
  }) async {
    if (!_hasActionsFor(entry) || _mutating || _menuOpen) return;
    _menuOpen = true;
    _focus.requestFocus();
    setState(() => _selected = entry?.relativePath);
    final l10n = context.l10n;
    final generation = _generation;
    var external = false;
    try {
      if (widget.onMutate != null) {
        external = (await _clipboard.read())?.paths.isNotEmpty == true;
      }
    } catch (error) {
      if (mounted) _showError(error);
    }
    if (!mounted || generation != _generation) {
      _menuOpen = false;
      return;
    }
    final mutable =
        entry != null &&
        !(widget.protectWorkspaceRoots && !entry.relativePath.contains('/'));
    final actions = <SidebarMenuAction<_FileAction>>[
      if (entry != null &&
          !entry.isDirectory &&
          widget.onOpenWorkspaceFile != null)
        SidebarMenuAction(
          value: _FileAction.openExternally,
          icon: Icons.open_in_new,
          label: _openingExternally
              ? l10n.workspaceFileOpening
              : l10n.openInOtherApp,
          enabled: !_openingExternally,
        ),
      if (widget.onMutate != null) ...[
        for (final directoryAction in [false, true])
          SidebarMenuAction(
            value: directoryAction
                ? _FileAction.createDirectory
                : _FileAction.createFile,
            icon: directoryAction
                ? Icons.create_new_folder_outlined
                : Icons.note_add_outlined,
            label: directoryAction
                ? l10n.workspaceNewFolder
                : l10n.workspaceNewFile,
            enabled: !(widget.protectWorkspaceRoots && directory.isEmpty),
          ),
        if (entry != null) ...[
          SidebarMenuAction(
            value: _FileAction.rename,
            icon: Icons.edit_outlined,
            label: l10n.workspaceFileRename,
            enabled: mutable,
          ),
          SidebarMenuAction(
            value: _FileAction.copy,
            icon: Icons.copy_outlined,
            label: l10n.workspaceFileCopy,
          ),
          SidebarMenuAction(
            value: _FileAction.cut,
            icon: Icons.content_cut,
            label: l10n.workspaceFileCut,
            enabled: mutable,
          ),
        ],
        SidebarMenuAction(
          value: _FileAction.paste,
          icon: Icons.content_paste,
          label: l10n.workspaceFilePaste,
          enabled: _canPaste(directory, external: external),
        ),
        if (entry != null)
          SidebarMenuAction(
            value: _FileAction.delete,
            icon: Icons.delete_outline,
            label: l10n.delete,
            enabled: mutable,
            danger: true,
            dividerBefore: true,
          ),
      ],
    ];
    final action = await showSidebarContextMenu(
      context,
      position: position,
      actions: actions,
    );
    _menuOpen = false;
    if (!mounted || generation != _generation || action == null) return;
    switch (action) {
      case _FileAction.createFile:
      case _FileAction.createDirectory:
        await _create(directory, action == _FileAction.createDirectory);
      case _FileAction.openExternally:
        await _openExternally(entry!);
      case _FileAction.copy:
      case _FileAction.cut:
        await _copy(entry!, cut: action == _FileAction.cut);
      case _FileAction.rename:
        await _rename(entry!);
      case _FileAction.paste:
        await _paste(directory);
      case _FileAction.delete:
        await _delete(entry!);
    }
  }

  /// Opens the listed VFS address through the shared platform host capability.
  Future<void> _openExternally(WorkspaceFileEntry entry) async {
    if (_openingExternally) return;
    final generation = _generation;
    setState(() => _openingExternally = true);
    try {
      await widget.onOpenWorkspaceFile!(entry.path);
    } catch (error) {
      if (mounted && generation == _generation) _showError(error);
    } finally {
      if (mounted) setState(() => _openingExternally = false);
    }
  }

  /// Creates an entry inside the selected directory through the shared mutation API.
  Future<void> _create(String directory, bool folder) async {
    if (_mutating || (widget.protectWorkspaceRoots && directory.isEmpty)) {
      return;
    }
    final generation = _generation;
    final name = await showOperitDialog<String>(
      context: context,
      useRootNavigator: false,
      builder: (_) => WorkspaceFileRenameDialog(
        entry: WorkspaceFileEntry(
          name: '',
          path: '',
          relativePath: '',
          isDirectory: folder,
          size: 0,
          lastModified: '',
          syncPolicyValid: null,
        ),
        title: folder
            ? context.l10n.workspaceNewFolder
            : context.l10n.workspaceNewFile,
      ),
    );
    if (!mounted || generation != _generation || name == null) return;
    _expanded.add(directory);
    await _mutate(
      folder
          ? WorkspaceFileOperation.createDirectory
          : WorkspaceFileOperation.createFile,
      _joinPath(directory, name),
      null,
    );
  }

  /// Renames an entry within its current parent directory.
  Future<void> _rename(WorkspaceFileEntry entry) async {
    final generation = _generation;
    final name = await showOperitDialog<String>(
      context: context,
      useRootNavigator: false,
      builder: (_) => WorkspaceFileRenameDialog(entry: entry),
    );
    if (!mounted ||
        generation != _generation ||
        name == null ||
        name == entry.name) {
      return;
    }
    await _mutate(
      WorkspaceFileOperation.move,
      entry.relativePath,
      _joinPath(_parentPath(entry.relativePath), name),
    );
  }

  Future<void> _delete(WorkspaceFileEntry entry) async {
    final generation = _generation;
    if (entry.isDirectory) {
      final l10n = context.l10n;
      final confirmed = await showOperitDialog<bool>(
        context: context,
        useRootNavigator: false,
        builder: (context) => AlertDialog(
          title: Text(l10n.workspaceDeleteFolderTitle),
          content: Text(l10n.workspaceDeleteFolderMessage(entry.name)),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: Text(l10n.cancel),
            ),
            FilledButton(
              style: FilledButton.styleFrom(
                backgroundColor: Theme.of(context).colorScheme.error,
              ),
              onPressed: () => Navigator.pop(context, true),
              child: Text(l10n.delete),
            ),
          ],
        ),
      );
      if (confirmed != true) return;
    }
    if (!mounted || generation != _generation) return;
    await _mutate(WorkspaceFileOperation.delete, entry.relativePath, null);
  }

  Future<void> _paste(String directory) async {
    final generation = _generation;
    if (_mutating) return;
    final target = _clipboard;
    setState(() => _mutating = true);
    try {
      final snapshot = await target.read();
      if (!mounted ||
          generation != _generation ||
          !_canPaste(directory, external: snapshot?.paths.isNotEmpty == true))
        return;
      final clipboard = target.value;
      if (clipboard == null) {
        await target.importFiles!(directory, snapshot!.paths, snapshot.cut);
        if (mounted) widget.onFilesChanged?.call();
        if (snapshot.cut) await target.finishCut(snapshot.revision);
        return;
      }
      final entry = clipboard.entry;
      var destination = _joinPath(directory, entry.name);
      if (!clipboard.cut && destination == entry.relativePath) {
        final entries = await widget.onListDirectory(directory);
        if (!mounted || generation != _generation) return;
        final names = entries.map((entry) => entry.name).toSet();
        final dot = entry.isDirectory ? -1 : entry.name.lastIndexOf('.');
        final stem = dot > 0 ? entry.name.substring(0, dot) : entry.name;
        final suffix = dot > 0 ? entry.name.substring(dot) : '';
        var index = 1;
        String name;
        do {
          name = '${context.l10n.workspaceFileCopyName(stem, index++)}$suffix';
        } while (names.contains(name));
        destination = _joinPath(directory, name);
      }
      if (!mounted || generation != _generation) return;
      await _mutate(
        clipboard.cut
            ? WorkspaceFileOperation.move
            : WorkspaceFileOperation.copy,
        entry.relativePath,
        destination,
      );
    } catch (error) {
      if (mounted) _showError(error);
    } finally {
      if (mounted) setState(() => _mutating = false);
    }
  }

  Future<void> _mutate(
    WorkspaceFileOperation operation,
    String path,
    String? destination,
  ) async {
    final mutate = widget.onMutate;
    if (mutate == null) return;
    setState(() => _mutating = true);
    try {
      await mutate(operation, path, destination);
      if (!mounted) return;
      final clipboard = _clipboard.value;
      if (operation != WorkspaceFileOperation.copy &&
          clipboard != null &&
          (clipboard.entry.relativePath == path ||
              clipboard.entry.relativePath.startsWith('$path/'))) {
        _clipboard.value = null;
        if (clipboard.published && clipboard.cut) {
          await _clipboard.finishCut(clipboard.revision!);
        }
        if (!mounted) return;
      }
      // Forget stale expanded branches below a moved/deleted entry.
      if (operation != WorkspaceFileOperation.copy) {
        _expanded.removeWhere(
          (value) => value == path || value.startsWith('$path/'),
        );
        _selected = destination;
      }
      widget.onFilesChanged?.call();
    } catch (error) {
      if (mounted) _showError(error);
    } finally {
      if (mounted) setState(() => _mutating = false);
    }
  }

  void _showError(Object error) {
    ScaffoldMessenger.of(context).showSnackBar(
      SnackBar(
        content: Text(
          context.l10n.workspaceFileOperationFailed(error.toString()),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final rows = _visibleRows();
    final rowHeight = math.max(
      30.0,
      MediaQuery.textScalerOf(context).scale(13) *
              (theme.textTheme.bodySmall?.height ?? 1.4) +
          8,
    );
    final rootName =
        widget.rootLabel
            .replaceAll('\\', '/')
            .split('/')
            .where((part) => part.isNotEmpty)
            .lastOrNull ??
        widget.rootLabel;
    return Column(
      children: [
        Semantics(
          expanded: _rootExpanded,
          child: InkWell(
            onLongPress: widget.onMutate == null
                ? null
                : () => _showActions(
                    (context.findRenderObject()! as RenderBox).localToGlobal(
                      const Offset(20, 20),
                    ),
                    directory: widget.rootPath,
                  ),
            onSecondaryTapUp: widget.onMutate == null
                ? null
                : (details) => _showActions(
                    details.globalPosition,
                    directory: widget.rootPath,
                  ),
            onTap: () => setState(() => _rootExpanded = !_rootExpanded),
            child: SizedBox(
              height: rowHeight + 4,
              child: Row(
                children: [
                  const SizedBox(width: 6),
                  Icon(
                    _rootExpanded ? Icons.expand_more : Icons.chevron_right,
                    size: 18,
                  ),
                  const SizedBox(width: 4),
                  Icon(Icons.folder_outlined, size: 16, color: colors.primary),
                  const SizedBox(width: 6),
                  Expanded(
                    child: SingleChildScrollView(
                      key: ValueKey(rootName),
                      scrollDirection: Axis.horizontal,
                      child: Text(
                        rootName,
                        maxLines: 1,
                        softWrap: false,
                        style: theme.textTheme.bodySmall?.copyWith(
                          fontWeight: OperitFontWeight.bold,
                        ),
                      ),
                    ),
                  ),
                  if (widget.onMutate != null)
                    for (final folder in [false, true])
                      IconButton(
                        visualDensity: VisualDensity.compact,
                        tooltip: folder
                            ? context.l10n.workspaceNewFolder
                            : context.l10n.workspaceNewFile,
                        icon: Icon(
                          folder
                              ? Icons.create_new_folder_outlined
                              : Icons.note_add_outlined,
                          size: 17,
                        ),
                        onPressed:
                            _mutating ||
                                (widget.protectWorkspaceRoots &&
                                    _selected == null)
                            ? null
                            : () {
                                final selected = rows
                                    .where((row) => row.path == _selected)
                                    .firstOrNull
                                    ?.entry;
                                final directory = selected == null
                                    ? widget.rootPath
                                    : selected.isDirectory
                                    ? selected.relativePath
                                    : _parentPath(selected.relativePath);
                                _create(directory, folder);
                              },
                      ),
                  const SizedBox(width: 4),
                ],
              ),
            ),
          ),
        ),
        Expanded(
          child: Focus(
            focusNode: _focus,
            onKeyEvent: (_, event) => _onKey(event, rows, rowHeight),
            child: ScrollConfiguration(
              behavior: ScrollConfiguration.of(context).copyWith(
                dragDevices: const {
                  PointerDeviceKind.touch,
                  PointerDeviceKind.mouse,
                  PointerDeviceKind.trackpad,
                  PointerDeviceKind.stylus,
                },
              ),
              child: GestureDetector(
                behavior: HitTestBehavior.opaque,
                onTap: () {
                  _focus.requestFocus();
                  setState(() => _selected = null);
                },
                onLongPressStart: widget.onMutate == null
                    ? null
                    : (details) => _showActions(
                        details.globalPosition,
                        directory: widget.rootPath,
                      ),
                onSecondaryTapUp: widget.onMutate == null
                    ? null
                    : (details) => _showActions(
                        details.globalPosition,
                        directory: widget.rootPath,
                      ),
                child: Scrollbar(
                  controller: _scroll,
                  child: ListView.builder(
                    controller: _scroll,
                    primary: false,
                    padding: const EdgeInsets.only(bottom: 8),
                    itemExtent: rowHeight,
                    itemCount: rows.length,
                    itemBuilder: (context, index) =>
                        _buildRow(context, rows[index]),
                  ),
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }

  Widget _buildRow(BuildContext context, _TreeRow row) {
    final colors = Theme.of(context).colorScheme;
    final l10n = context.l10n;
    final entry = row.entry;
    final selected = entry != null && _selected == row.path;
    final opened = entry != null && _expanded.contains(row.path);
    final loading = entry == null && _loading.contains(row.path);
    final error = _errors[row.path];
    final label =
        entry?.name ??
        (loading
            ? l10n.loading
            : error != null
            ? error.toString()
            : l10n.emptyFolder);
    return LayoutBuilder(
      builder: (context, constraints) {
        final indent = math.min(
          row.depth * 16.0,
          math.max(0.0, constraints.maxWidth - 110),
        );
        return Semantics(
          selected: selected,
          expanded: entry?.isDirectory == true ? opened : null,
          child: Material(
            color: selected
                ? colors.primary.withValues(alpha: 0.12)
                : Colors.transparent,
            child: GestureDetector(
              onLongPressStart: !_hasActionsFor(entry)
                  ? null
                  : (details) => _showActions(
                      details.globalPosition,
                      entry: entry,
                      directory: entry?.isDirectory == true
                          ? row.path
                          : entry != null
                          ? _parentPath(row.path)
                          : row.path,
                    ),
              child: InkWell(
                onSecondaryTapUp: !_hasActionsFor(entry)
                    ? null
                    : (details) => _showActions(
                        details.globalPosition,
                        entry: entry,
                        directory: entry?.isDirectory == true
                            ? row.path
                            : entry != null
                            ? _parentPath(row.path)
                            : row.path,
                      ),
                canRequestFocus: false,
                onTap: entry != null
                    ? () => _activate(entry)
                    : error != null
                    ? () => setState(() {
                        _load(row.path);
                      })
                    : null,
                child: Opacity(
                  opacity:
                      entry != null &&
                          _clipboard.value?.cut == true &&
                          _clipboard.value?.entry.relativePath == row.path
                      ? 0.45
                      : 1,
                  child: Tooltip(
                    triggerMode: !_hasActionsFor(entry)
                        ? null
                        : TooltipTriggerMode.manual,
                    message: entry?.relativePath ?? error?.toString() ?? label,
                    child: Stack(
                      alignment: Alignment.centerLeft,
                      children: [
                        for (
                          var level = 0;
                          level < row.depth && level * 16 < indent;
                          level++
                        )
                          Positioned(
                            left: 14 + level * 16,
                            top: 0,
                            bottom: 0,
                            child: VerticalDivider(
                              width: 1,
                              thickness: 1,
                              color: colors.outlineVariant.withValues(
                                alpha: 0.45,
                              ),
                            ),
                          ),
                        Padding(
                          padding: EdgeInsets.only(left: 6 + indent, right: 10),
                          child: Row(
                            children: [
                              SizedBox(
                                width: 18,
                                child: entry?.isDirectory == true
                                    ? Icon(
                                        opened
                                            ? Icons.expand_more
                                            : Icons.chevron_right,
                                        size: 16,
                                        color: colors.onSurfaceVariant,
                                      )
                                    : null,
                              ),
                              const SizedBox(width: 4),
                              if (entry != null)
                                entry.isDirectory
                                    ? Icon(
                                        opened
                                            ? Icons.folder_open
                                            : Icons.folder,
                                        size: 16,
                                        color: const Color(0xFFD4AD6A),
                                      )
                                    : buildWorkspaceFileIcon(
                                        entry.name,
                                        size: 16,
                                      )
                              else if (loading)
                                const SizedBox.square(
                                  dimension: 14,
                                  child: M3LoadingIndicator(strokeWidth: 1.5),
                                )
                              else
                                Icon(
                                  error != null
                                      ? Icons.error_outline
                                      : Icons.folder_off_outlined,
                                  size: 14,
                                  color: error != null
                                      ? colors.error
                                      : colors.onSurfaceVariant,
                                ),
                              const SizedBox(width: 6),
                              if (entry == null &&
                                  !loading &&
                                  error != null) ...[
                                Text(
                                  l10n.retry,
                                  style: Theme.of(context).textTheme.bodySmall
                                      ?.copyWith(color: colors.error),
                                ),
                                const SizedBox(width: 8),
                              ],
                              Expanded(
                                child: SingleChildScrollView(
                                  key: ValueKey(row.path),
                                  scrollDirection: Axis.horizontal,
                                  child: Text(
                                    label,
                                    maxLines: 1,
                                    softWrap: false,
                                    style: Theme.of(context).textTheme.bodySmall
                                        ?.copyWith(
                                          fontSize: 13,
                                          color: error != null && entry == null
                                              ? colors.error
                                              : entry == null
                                              ? colors.onSurfaceVariant
                                              : colors.onSurface,
                                        ),
                                  ),
                                ),
                              ),
                            ],
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        );
      },
    );
  }
}

enum _FileAction {
  openExternally,
  rename,
  copy,
  cut,
  paste,
  delete,
  createFile,
  createDirectory,
}

class _TreeRow {
  const _TreeRow.entry(WorkspaceFileEntry this.entry, this.depth)
    : _messagePath = null;
  const _TreeRow.message(String path, this.depth)
    : entry = null,
      _messagePath = path;

  final WorkspaceFileEntry? entry;
  final String? _messagePath;
  final int depth;
  String get path => entry?.relativePath ?? _messagePath!;
}
