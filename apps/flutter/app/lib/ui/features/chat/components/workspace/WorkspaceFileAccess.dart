// ignore_for_file: file_names

import 'package:flutter/foundation.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';

/// Keeps one local copy across renderer changes and tab remounts.
class WorkspaceFileAccess extends ChangeNotifier {
  /// A remote file carries the operation that materializes its local copy.
  WorkspaceFileAccess(this.size, {this.download, this.checkCopy});

  final int size;
  final Future<String> Function(String path)? download;
  final Future<void> Function(String path)? checkCopy;
  String? _localPath;
  bool _downloading = false;

  String? get localPath => _localPath;
  bool get downloading => _downloading;
  bool get needsDownload => download != null && _localPath == null;

  /// Inspects ownership on the runtime that resolves the file, including self aliases.
  static Future<WorkspaceFileAccess> inspect(
    GeneratedCoreProxyClients clients,
    String path,
  ) async {
    final service = clients.application.workspaceService();
    final info = await service.inspectWorkspaceFile(path: path);
    return WorkspaceFileAccess(
      info.size,
      download: info.remote
          ? (address) => service.downloadWorkspaceFile(path: address)
          : null,
      checkCopy: (address) async {
        await service.inspectWorkspaceFile(path: address);
      },
    );
  }

  /// Returns an evicted tab to the download state without starting a transfer.
  Future<void> openCopy(AsyncCallback open) async {
    final copy = _localPath;
    if (copy != null && checkCopy != null) {
      try {
        await checkCopy!(copy);
      } catch (_) {
        _localPath = null;
        notifyListeners();
        rethrow;
      }
    }
    await open();
  }

  /// Publishes the path only after the transfer has completed and the file is visible.
  Future<void> downloadToDevice(String path) async {
    if (!needsDownload || downloading) return;
    _downloading = true;
    notifyListeners();
    try {
      _localPath = await download!(path);
    } finally {
      _downloading = false;
      notifyListeners();
    }
  }
}
