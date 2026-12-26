// ignore_for_file: file_names

import 'package:flutter/foundation.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart'
    show WorkspaceDownloadProgress;

/// Formats both transferred and total byte counts with the same units.
String workspaceFileSize(int bytes) {
  const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB'];
  var size = bytes.toDouble();
  var index = 0;
  while (size >= 1024 && index < units.length - 1) {
    size /= 1024;
    index++;
  }
  return '${size.toStringAsFixed(index == 0 ? 0 : 1)} ${units[index]}';
}

/// Keeps one local copy across renderer changes and tab remounts.
class WorkspaceFileAccess extends ChangeNotifier {
  /// Seeds the transfer with the length of the existing staged file.
  WorkspaceFileAccess(
    this.size, {
    this.download,
    this.discard,
    this.checkCopy,
    this.resumeOffset,
    int downloadedBytes = 0,
  }) : _downloadedBytes = downloadedBytes;

  final int size;
  final Future<WorkspaceDownloadProgress> Function(String path, int offset)?
  download;
  final AsyncCallback? discard;
  final Future<int> Function()? resumeOffset;
  final Future<void> Function(String path)? checkCopy;
  String? _localPath;
  int _downloadedBytes;
  bool _downloading = false;
  bool _pausing = false;
  bool _deleting = false;

  String? get localPath => _localPath;
  int get downloadedBytes => _downloadedBytes;
  bool get downloading => _downloading;
  bool get pausing => _pausing;
  bool get deleting => _deleting;
  bool get needsDownload => download != null && _localPath == null;

  /// Inspects ownership on the runtime that resolves the file, including self aliases.
  static Future<WorkspaceFileAccess> inspect(
    GeneratedCoreProxyClients clients,
    String path,
  ) async {
    final service = clients.application.workspaceService();
    final info = await service.inspectWorkspaceFile(path: path);
    if (!info.remote) return WorkspaceFileAccess(info.size);
    final key = info.downloadKey!;
    return WorkspaceFileAccess(
      info.size,
      downloadedBytes: info.downloadedBytes,
      resumeOffset: () async {
        final current = await service.inspectWorkspaceFile(path: path);
        if (current.downloadKey != key) {
          throw StateError(
            'Source file changed. Reopen the file to download the new version.',
          );
        }
        return current.downloadedBytes;
      },
      download: (address, offset) => service.downloadWorkspaceFileChunk(
        path: address,
        downloadKey: key,
        offset: offset,
        size: info.size,
      ),
      discard: () => service.discardWorkspaceDownload(downloadKey: key),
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
        _downloadedBytes = 0;
        notifyListeners();
        rethrow;
      }
    }
    await open();
  }

  /// Stops issuing ranges as soon as the in-flight write settles.
  void pause() {
    if (!_downloading || _pausing) return;
    _pausing = true;
    notifyListeners();
  }

  /// Keeps the resume offset until Core confirms that the partial file is gone.
  Future<void> deletePartial() async {
    if (!needsDownload || _downloading || _deleting || _downloadedBytes == 0) {
      return;
    }
    _deleting = true;
    notifyListeners();
    try {
      await discard!();
      _downloadedBytes = 0;
    } finally {
      _deleting = false;
      notifyListeners();
    }
  }

  /// Advances only by bytes committed to the device and keeps the offset on failure.
  Future<void> downloadToDevice(String path) async {
    if (!needsDownload || _downloading || _deleting) return;
    _downloading = true;
    notifyListeners();
    try {
      if (_downloadedBytes > 0 && resumeOffset != null) {
        _downloadedBytes = await resumeOffset!();
        notifyListeners();
      }
      while (!_pausing && _localPath == null) {
        final progress = await download!(path, _downloadedBytes);
        _downloadedBytes = progress.downloadedBytes;
        _localPath = progress.localPath;
        if (_localPath == null && !_pausing) notifyListeners();
      }
    } finally {
      _downloading = false;
      _pausing = false;
      notifyListeners();
    }
  }
}
