// ignore_for_file: file_names

import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/painting.dart';
import 'package:mime/mime.dart';
import 'package:xml/xml_events.dart';

import '../../core/bridge/PlatformCoreProxy.dart';
import '../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../core/logging/ClientLogger.dart';
import '../../core/proxy/generated/CoreProxyClients.g.dart';

/// Shares immutable data-URI bytes so Flutter can reuse the same decoded image.
/// The LRU bounds both entry count and retained source/byte memory. Mutable VFS
/// and OS files keep their ordinary resolution and freshness behavior.
class DataImageCache {
  /// Sets limits on the number and size of retained data images.
  DataImageCache({
    this.maximumEntries = 64,
    this.maximumBytes = 8 * 1024 * 1024,
  });

  final int maximumEntries;
  final int maximumBytes;
  final _providers = <String, MemoryImage>{};
  int _retainedBytes = 0;

  /// Reuses the provider for identical immutable data.
  MemoryImage resolve(String source) {
    final existing = _providers.remove(source);
    if (existing != null) {
      _providers[source] = existing;
      return existing;
    }
    final provider = MemoryImage(UriData.parse(source).contentAsBytes());
    final size = source.length * 2 + provider.bytes.length;
    if (maximumEntries <= 0 || size > maximumBytes) return provider;
    while (_providers.isNotEmpty &&
        (_providers.length >= maximumEntries ||
            _retainedBytes + size > maximumBytes)) {
      final oldest = _providers.keys.first;
      final removed = _providers.remove(oldest)!;
      _retainedBytes -= oldest.length * 2 + removed.bytes.length;
    }
    _providers[source] = provider;
    _retainedBytes += size;
    return provider;
  }
}

final _dataImages = DataImageCache();

/// Uses Flutter's bounded image cache to coalesce VFS reads and image decoding.
/// The owner separates independent sessions/readers; changing a mutable image
/// at the same path requires evict(), just like FileImage and NetworkImage.
@immutable
class VfsImageProvider extends ImageProvider<VfsImageProvider> {
  /// Binds a path to the reader and cache owner for its session.
  const VfsImageProvider({
    required this.path,
    required this.owner,
    required this.readBytes,
    this.clients = imageSourceClients,
  });

  final String path;
  final Object owner;
  final Future<Uint8List> Function(String path) readBytes;
  final GeneratedCoreProxyClients clients;

  /// Uses the path and owner as the Flutter image cache key.
  @override
  Future<VfsImageProvider> obtainKey(ImageConfiguration configuration) =>
      SynchronousFuture(this);

  /// Loads the image frames through the supplied VFS reader.
  @override
  ImageStreamCompleter loadImage(
    VfsImageProvider key,
    ImageDecoderCallback decode,
  ) => MultiFrameImageStreamCompleter(
    codec: _load(decode),
    scale: 1,
    debugLabel: path,
    informationCollector: () => <DiagnosticsNode>[
      StringProperty('VFS image path', path),
    ],
  );

  /// Reads and decodes bytes, evicting the cache entry when loading fails.
  Future<ui.Codec> _load(ImageDecoderCallback decode) async {
    Uint8List? bytes;
    try {
      bytes = await readBytes(path);
      if (bytes.isEmpty) throw StateError('VFS image is empty: $path');
      final displayBytes = await readImageDisplayBytes(bytes, clients: clients);
      return await decode(await ui.ImmutableBuffer.fromUint8List(displayBytes));
    } catch (error, stackTrace) {
      PaintingBinding.instance.imageCache.evict(this);
      ClientLogger.e(
        'VFS image load/decode failed path=$path '
        'bytes=${bytes?.length} '
        'mime=${bytes == null ? null : lookupMimeType(path, headerBytes: bytes)}',
        tag: 'ImageDecode',
        error: error,
        stackTrace: stackTrace,
      );
      rethrow;
    }
  }

  /// Shares decoded images within the same owner and path.
  @override
  bool operator ==(Object other) =>
      other is VfsImageProvider && other.path == path && other.owner == owner;

  /// Hashes the same fields used for cache key equality.
  @override
  int get hashCode => Object.hash(path, owner);
}

const imageSourceClients = GeneratedCoreProxyClients(
  ProxyCoreRuntimeBridge(coreProxy: platformCoreProxy),
);

/// Reads HEIF through the existing runtime image service using library MIME detection.
Future<Uint8List> readImageDisplayBytes(
  Uint8List bytes, {
  GeneratedCoreProxyClients clients = imageSourceClients,
}) async {
  final mimeType = lookupMimeType('', headerBytes: bytes);
  if (!const {
    'image/heic',
    'image/heif',
    'image/heic-sequence',
    'image/heif-sequence',
  }.contains(mimeType)) {
    return bytes;
  }
  final result = await clients.servicesRuntimeHostInteractionService
      .imageBytes(url: Uri.dataFromBytes(bytes, mimeType: mimeType!).toString())
      .first;
  if (result.error != null) throw StateError(result.error!);
  return result.bytes;
}

/// Gives known VFS roots precedence even when wrapped in a file URI.
String? vfsImagePath(String source) {
  final uri = Uri.tryParse(source);
  final explicitVfs = uri?.scheme == 'vfs' || uri?.scheme == 'operit-vfs';
  final qualified = RegExp(
    r'^[^/\\:]{2,}:(//?(?:app|operitapp|mnt|virtual)(?:/|$).*)$',
  ).firstMatch(source);
  if (!explicitVfs && qualified != null) return source;
  final String path;
  if (explicitVfs) {
    final host = uri!.host;
    path = host.isEmpty || host == 'localhost' ? uri.path : '/$host${uri.path}';
  } else {
    // Virtual file URIs keep decoded URI separators on every operating system.
    path =
        uri?.scheme == 'file' && (uri!.host.isEmpty || uri.host == 'localhost')
        ? Uri.decodeComponent(uri.path)
        : source;
  }
  if (explicitVfs ||
      path == '/app' ||
      path.startsWith('/app/') ||
      path == '/mnt' ||
      path.startsWith('/mnt/') ||
      path == '/operitapp' ||
      path.startsWith('/operitapp/') ||
      path == '/virtual' ||
      path.startsWith('/virtual/') ||
      path.startsWith('runtime/')) {
    return path;
  }
  return null;
}

/// Selects an image provider for a data URI, VFS path, native file, or URL.
Future<ImageProvider> resolveImageProvider(
  String source, {
  required Future<Uint8List> Function(String path) readVfsBytes,
  Object? vfsOwner,
}) async {
  // Data URIs cannot name a VFS file. Check their fixed scheme before the
  // generic URI parser scans a multi-megabyte avatar twice on every cache hit.
  if (source.startsWith('data:')) return _dataImages.resolve(source);
  final vfs = vfsImagePath(source);
  if (vfs != null) {
    return VfsImageProvider(
      path: vfs,
      owner: vfsOwner ?? readVfsBytes,
      readBytes: readVfsBytes,
    );
  }
  final uri = Uri.tryParse(source);
  return switch (uri?.scheme) {
    'data' => _dataImages.resolve(source),
    'file' => FileImage(File.fromUri(uri!)),
    _ =>
      source.startsWith('/') ? FileImage(File(source)) : NetworkImage(source),
  };
}

/// Selects vector decoding from an explicit SVG MIME type or URI path.
bool isSvgImageSource(String source) {
  final uri = Uri.tryParse(source);
  if (uri == null) return false;
  if (uri.scheme == 'data') return uri.data?.mimeType == 'image/svg+xml';
  return uri.path.toLowerCase().endsWith('.svg');
}

/// Recognizes extensionless SVG responses by their XML root element.
bool isSvgImageBytes(Uint8List bytes) {
  if (lookupMimeType('', headerBytes: bytes) != null) return false;
  try {
    for (final event in parseEvents(utf8.decode(bytes))) {
      if (event is XmlStartElementEvent) return event.localName == 'svg';
    }
  } on FormatException {
    return false;
  }
  return false;
}

/// Reuses immutable data-URI bytes across rebuilds within a bounded cache.
/// Malformed input is reported as invalid data.
Uint8List? dataImageBytes(String imageUrl) {
  final trimmed = imageUrl.trim();
  if (!trimmed.toLowerCase().startsWith('data:image/')) {
    return null;
  }
  try {
    return _dataImages.resolve(trimmed).bytes;
  } on FormatException {
    return null;
  }
}
