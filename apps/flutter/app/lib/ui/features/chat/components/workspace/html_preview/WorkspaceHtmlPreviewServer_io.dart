// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';

import '../file_preview/WorkspaceMediaSource.dart';
import 'WorkspaceHtmlPreviewServer.dart';
import 'WorkspaceHtmlPreviewTheme.dart';

/// Gives one player a private, short-lived loopback URL for a single resource.
Future<WorkspaceMediaSource> serveWorkspaceMedia(
  WorkspaceMediaFile media,
) async {
  final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
  final random = Random.secure();
  final token = List.generate(
    16,
    (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
  ).join();
  final uri = Uri(
    scheme: 'http',
    host: server.address.address,
    port: server.port,
    pathSegments: [token, 'media.${media.extension}'],
  );
  var closed = false;
  server.listen((request) async {
    final response = request.response;
    var disconnected = false;
    unawaited(
      response.done.then<void>(
        (_) => disconnected = true,
        onError: (Object _) => disconnected = true,
      ),
    );
    try {
      if (request.uri.path != uri.path) {
        response.statusCode = HttpStatus.notFound;
      } else if (request.method != 'GET' && request.method != 'HEAD') {
        response.statusCode = HttpStatus.methodNotAllowed;
      } else {
        final range = media.describe(
          request.headers[HttpHeaders.rangeHeader]?.join(','),
        );
        response.statusCode = range.status;
        range.headers.forEach(response.headers.set);
        if (request.method == 'GET') {
          var offset = range.start;
          while (!closed && !disconnected && offset <= range.end) {
            final bytes = await media.block(offset, range.end);
            if (closed || disconnected) return;
            response.add(bytes);
            await response.flush();
            offset += bytes.length;
          }
        }
      }
      await response.close();
    } on Object {
      // Terminate an incomplete response when seeking, disconnecting, or losing the source.
      if (!closed && !disconnected) response.deadline = Duration.zero;
    }
  });
  return WorkspaceMediaSource(uri, () async {
    closed = true;
    await server.close(force: true);
  });
}

class WorkspaceHtmlPreviewServerImpl implements WorkspaceHtmlPreviewServer {
  WorkspaceHtmlPreviewServerImpl({required this.onReadWorkspaceFileBytes}) {
    _onReadWorkspaceFileBytes = onReadWorkspaceFileBytes;
  }

  static const int _workspacePreviewPort = 8093;
  static HttpServer? _server;
  static StreamSubscription<HttpRequest>? _subscription;
  static WorkspaceHtmlFileReader? _onReadWorkspaceFileBytes;

  final WorkspaceHtmlFileReader onReadWorkspaceFileBytes;

  @override
  Future<Uri> start(String entryPath) async {
    final server =
        _server ??
        await HttpServer.bind(
          InternetAddress.loopbackIPv4,
          _workspacePreviewPort,
          shared: true,
        );
    _server = server;
    _subscription ??= server.listen(_handleRequest);
    return Uri(
      scheme: 'http',
      host: server.address.address,
      port: server.port,
      path: _encodeWorkspacePath(entryPath),
    );
  }

  @override
  Future<void> stop() async {
    _onReadWorkspaceFileBytes = onReadWorkspaceFileBytes;
  }

  static Future<void> _handleRequest(HttpRequest request) async {
    final relativePath = _workspaceRequestPath(request.uri.path);
    try {
      final reader = _onReadWorkspaceFileBytes!;
      final bytes = await reader(relativePath);
      final contentType = _contentTypeForPath(relativePath);
      request.response.headers.contentType = contentType;
      request.response.headers.set('Access-Control-Allow-Origin', '*');
      request.response.add(
        contentType.mimeType == 'text/html'
            ? utf8.encode(
                await applyWorkspaceHtmlPreviewTheme(
                  utf8.decode(bytes, allowMalformed: true),
                ),
              )
            : bytes,
      );
      await request.response.close();
    } on Object catch (error) {
      request.response.statusCode = HttpStatus.notFound;
      request.response.headers.contentType = ContentType.text;
      request.response.write(error.toString());
      await request.response.close();
    }
  }
}

String _workspaceRequestPath(String path) {
  final relativePath = _decodeWorkspacePath(path);
  if (relativePath.isEmpty) {
    return 'index.html';
  }
  return relativePath;
}

String _encodeWorkspacePath(String path) {
  final segments = path
      .replaceAll('\\', '/')
      .split('/')
      .where((segment) => segment.isNotEmpty)
      .toList(growable: false);
  return Uri(pathSegments: segments).path;
}

String _decodeWorkspacePath(String path) {
  return Uri.decodeFull(path).replaceFirst(RegExp(r'^/+'), '');
}

ContentType _contentTypeForPath(String path) {
  final extension = path.split('.').last.toLowerCase();
  switch (extension) {
    case 'html':
    case 'htm':
      return ContentType.html;
    case 'css':
      return ContentType('text', 'css', charset: 'utf-8');
    case 'js':
    case 'mjs':
    case 'cjs':
      return ContentType('application', 'javascript', charset: 'utf-8');
    case 'json':
      return ContentType.json;
    case 'svg':
      return ContentType('image', 'svg+xml');
    case 'png':
      return ContentType('image', 'png');
    case 'jpg':
    case 'jpeg':
      return ContentType('image', 'jpeg');
    case 'gif':
      return ContentType('image', 'gif');
    case 'webp':
      return ContentType('image', 'webp');
    case 'mp3':
      return ContentType('audio', 'mpeg');
    case 'wav':
      return ContentType('audio', 'wav');
    case 'mp4':
    case 'm4v':
      return ContentType('video', 'mp4');
    case 'webm':
      return ContentType('video', 'webm');
    case 'txt':
    case 'md':
    case 'log':
      return ContentType.text;
  }
  return ContentType.binary;
}
