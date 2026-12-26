// ignore_for_file: file_names

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;

/// Uses the generated Core workspace entry directly in Flutter.
typedef WorkspaceFileEntry = core_proxy.WorkspaceFileEntry;

enum WorkspaceFileOperation { delete, copy, move, createFile, createDirectory }

typedef WorkspaceFileMutation =
    Future<void> Function(
      WorkspaceFileOperation operation,
      String path,
      String? destinationPath,
    );

class WorkspaceFileClipboardEntry {
  const WorkspaceFileClipboardEntry(
    this.entry, {
    required this.cut,
    this.revision,
    this.published = false,
  });
  final WorkspaceFileEntry entry;
  final bool cut;
  final int? revision;
  final bool published;
}

/// Shared by the file tabs in one chat; cleared when the workspace changes.
class WorkspaceFileClipboard
    extends ValueNotifier<WorkspaceFileClipboardEntry?> {
  WorkspaceFileClipboard({this.publishFile, this.importFiles}) : super(null);

  final Future<int?> Function(String path, bool cut)? publishFile;
  final Future<void> Function(String directory, List<String> paths, bool cut)?
  importFiles;
  static const _host = OptionalMethodChannel('operit/runtime');

  /// Drops a cached selection when another application replaces the clipboard.
  Future<({int revision, List<String> paths, bool cut})?> read() async {
    if (publishFile == null) return null;
    final data = await _host.invokeMapMethod<String, Object?>(
      'readWorkspaceClipboard',
    );
    if (data == null || !_active) return null;
    final revision = data['revision'] as int;
    if (value != null && value!.revision != revision) value = null;
    return (
      revision: revision,
      paths: (data['paths'] as List).cast<String>(),
      cut: data['cut'] as bool,
    );
  }

  bool _active = true;

  /// Publishes local items to the shell and keeps virtual items within the workspace.
  Future<void> copy(WorkspaceFileEntry entry, {required bool cut}) async {
    final snapshot = await read();
    if (!_active) return;
    final revision = snapshot == null
        ? null
        : await publishFile!(entry.relativePath, cut);
    if (!_active) return;
    value = WorkspaceFileClipboardEntry(
      entry,
      cut: cut,
      revision: revision ?? snapshot?.revision,
      published: revision != null,
    );
  }

  /// Consumes only the cut that completed, preserving any newer clipboard content.
  Future<void> finishCut(int revision) async {
    await _host.invokeMethod<void>('clearClipboardCut', {'revision': revision});
  }

  /// Discards late host replies when the panel closes.
  @override
  void dispose() {
    _active = false;
    super.dispose();
  }
}
