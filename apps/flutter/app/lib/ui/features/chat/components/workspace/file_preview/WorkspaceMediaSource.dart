// ignore_for_file: file_names

import 'dart:math';
import 'dart:typed_data';

import 'package:mime/mime.dart';
import 'package:file_selector/file_selector.dart';
import 'package:operit2/core/bridge/ProxyCoreRuntimeBridge.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';

import '../html_preview/WorkspaceHtmlPreviewServer_io.dart'
    if (dart.library.html) '../html_preview/WorkspaceHtmlPreviewServer_web.dart'
    as host;

/// A player URL and the lifetime of its file capability.
class WorkspaceMediaSource {
  const WorkspaceMediaSource(this.uri, this.close);

  final Uri uri;
  final Future<void> Function() close;

  /// Reads every interval with the same address and routing hints.
  static Future<WorkspaceMediaSource> open(
    String path, {
    String? directory,
    String? sourceNode,
    bool preferLocal = false,
    GeneratedCoreProxyClients clients = const GeneratedCoreProxyClients(
      ProxyCoreRuntimeBridge(),
    ),
  }) async {
    final service = clients.application.workspaceService();

    /// Requests only the interval needed by the player.
    Future<WorkspaceFileRange> read(int offset, int length) =>
        service.readFileRange(
          path: path,
          directory: directory,
          sourceNode: sourceNode,
          preferLocal: preferLocal,
          offset: offset,
          length: length,
        );
    return fromReader(path, read);
  }

  /// Exposes already selected host files through the same bounded range adapter.
  static Future<WorkspaceMediaSource> fromFile(XFile file, String name) async {
    final size = await file.length();
    return fromReader(name, (offset, length) async {
      final bytes = BytesBuilder(copy: false);
      if (offset < size) {
        await for (final chunk in file.openRead(
          offset,
          min(size, offset + length),
        )) {
          bytes.add(chunk);
        }
      }
      return WorkspaceFileRange(totalSize: size, bytes: bytes.takeBytes());
    });
  }

  /// Keeps just the initial block for player probing and repeated header requests.
  static Future<WorkspaceMediaSource> fromReader(
    String name,
    Future<WorkspaceFileRange> Function(int, int) read,
  ) async {
    final first = await read(0, 64 * 1024);
    return host.serveWorkspaceMedia(WorkspaceMediaFile(name, first, read));
  }
}

/// Serves a single VFS resource to a seekable player, retaining only its prefix.
class WorkspaceMediaFile {
  WorkspaceMediaFile(String path, this.first, this.read)
    : mimeType = lookupMimeType(path) ?? 'application/octet-stream',
      extension =
          RegExp(
            r'\.([a-zA-Z0-9]{1,10})$',
          ).firstMatch(path)?[1]?.toLowerCase() ??
          '';

  static const chunkSize = 512 * 1024;
  final WorkspaceFileRange first;
  final Future<WorkspaceFileRange> Function(int offset, int length) read;
  final String mimeType;
  final String extension;

  /// Computes a single inclusive HTTP range, including suffix and open-ended requests.
  ({int status, int start, int end, Map<String, String> headers}) describe(
    String? range,
  ) {
    final total = first.totalSize;
    var start = 0;
    var end = total - 1;
    var status = 200;
    final headers = {
      'Content-Type': mimeType,
      'Accept-Ranges': 'bytes',
      'Cache-Control': 'no-store',
    };
    if (range != null) {
      final match = RegExp(
        r'^bytes=(\d*)-(\d*)$',
        caseSensitive: false,
      ).firstMatch(range.trim());
      final from = match?[1];
      final to = match?[2];
      if (from == '') {
        final suffix = int.tryParse(to!) ?? 0;
        start = max(0, total - suffix);
      } else {
        start = int.tryParse(from ?? '') ?? -1;
        if (to != '') end = min(end, int.tryParse(to ?? '') ?? -1);
      }
      if (start < 0 || start > end) {
        status = 416;
        start = 0;
        end = -1;
        headers['Content-Range'] = 'bytes */$total';
      } else {
        status = 206;
        headers['Content-Range'] = 'bytes $start-$end/$total';
      }
    }
    headers['Content-Length'] = '${end - start + 1}';
    return (status: status, start: start, end: end, headers: headers);
  }

  /// Reads one block per downstream pull and rejects truncated or replaced sources.
  Future<Uint8List> block(int offset, int end) async {
    if (offset < 0 || end < offset || end >= first.totalSize) {
      throw RangeError('Invalid media interval');
    }
    if (offset < first.bytes.length) {
      return Uint8List.sublistView(
        first.bytes,
        offset,
        min(first.bytes.length, end + 1),
      );
    }
    final length = min(chunkSize, end - offset + 1);
    final next = await read(offset, length);
    if (next.totalSize != first.totalSize ||
        next.bytes.isEmpty ||
        next.bytes.length > length) {
      throw StateError('Unexpected media range response');
    }
    return next.bytes;
  }
}
