// ignore_for_file: file_names

import 'dart:convert';
import 'dart:typed_data';

import 'package:crypto/crypto.dart';
import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart';

import '../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../core/proxy/generated/CoreProxyClients.g.dart';

class ThemeAssetImport {
  /// Creates imported theme asset metadata.
  const ThemeAssetImport({
    required this.storagePath,
    required this.bytes,
    required this.fileName,
  });

  final String storagePath;
  final Uint8List bytes;
  final String fileName;
}

class ThemeAssetStore implements ThemeMediaAssetResolver {
  /// Creates a store backed by the runtime storage repository.
  ThemeAssetStore({
    GeneratedRepositoryRuntimeStorageRepositoryCoreProxy? runtimeStorage,
    ThemeFontRegistry? fontRegistry,
  }) : _fontRegistry = fontRegistry ?? ThemeFontRegistry(),
       _runtimeStorage =
           runtimeStorage ??
           const GeneratedCoreProxyClients(
             ProxyCoreRuntimeBridge(),
           ).repositoryRuntimeStorageRepository;

  final GeneratedRepositoryRuntimeStorageRepositoryCoreProxy _runtimeStorage;

  final ThemeFontRegistry _fontRegistry;

  static final _thumbnails = Expando<_ThemeThumbnailResolver>();

  /// Shares Flutter's image cache across previews backed by the same runtime.
  ThemeAssetResolver get thumbnails => _thumbnails[_runtimeStorage.bridge] ??=
      _ThemeThumbnailResolver(_runtimeStorage);

  /// Reads bounded VFS frames without a whole-file Base64 allocation.
  @override
  Stream<Uint8List> readStream(String reference) async* {
    final requestStack = StackTrace.current;
    var kind = ThemeAssetFailureKind.read;
    var offset = 0;
    try {
      while (true) {
        final encoded = await _runtimeStorage.readBase64Chunk(
          path: reference,
          offset: offset,
          length: _chunkBytes,
        );
        if (encoded == null) {
          kind = ThemeAssetFailureKind.missing;
          throw StateError('Theme asset is missing: $reference');
        }
        final bytes = base64Decode(encoded);
        if (bytes.isEmpty) break;
        if (bytes.length > _chunkBytes) {
          throw StateError('Theme asset chunk exceeds its byte budget');
        }
        offset += bytes.length;
        yield bytes;
      }
      if (offset == 0) {
        kind = ThemeAssetFailureKind.empty;
        throw StateError('Theme asset is empty: $reference');
      }
    } catch (error, stack) {
      throw ThemeAssetFailure.capture(
        reference: reference,
        stage: ThemeAssetStage.read,
        kind: kind,
        cause: error,
        originalStackTrace: stack,
        requestStackTrace: requestStack,
        byteLength: offset,
      );
    }
  }

  /// Prepares fonts before persisting a path that appearance will activate.
  Future<ThemeAssetImport> importFontFile(XFile file) async {
    if (await file.length() > themePrivateFontMaxBytes) {
      throw StateError(
        'Theme font exceeds the ${themePrivateFontMaxBytes ~/ (1024 * 1024)} MiB limit',
      );
    }
    return importFontBytes(
      bytes: await file.readAsBytes(),
      fileName: _themeAssetFileName(file),
    );
  }

  /// Imports an already-read device face without fabricating a local file path.
  Future<ThemeAssetImport> importFontBytes({
    required Uint8List bytes,
    required String fileName,
  }) async {
    if (fileName.trim().isEmpty) {
      throw StateError('theme asset file name is empty');
    }
    await _fontRegistry.registerBytes(reference: fileName, bytes: bytes);
    return importBytes(bytes: bytes, fileName: fileName);
  }

  /// Reads saved fonts in bounded frames, including fonts imported before this version.
  Future<Uint8List> readFontBytes(String storagePath) async {
    final content = BytesBuilder(copy: false);
    await for (final bytes in readStream(storagePath)) {
      if (content.length + bytes.length > themePrivateFontMaxBytes) {
        throw StateError('Theme asset byte budget exceeded: $storagePath');
      }
      content.add(bytes);
    }
    return content.takeBytes();
  }

  static const int _chunkBytes = 1024 * 1024;

  /// Splits file-picker frames to match the runtime's bounded transport budget.
  static Iterable<Uint8List> _chunks(Uint8List bytes) sync* {
    for (var offset = 0; offset < bytes.length; offset += _chunkBytes) {
      final end = offset + _chunkBytes;
      yield Uint8List.sublistView(
        bytes,
        offset,
        end < bytes.length ? end : bytes.length,
      );
    }
  }

  /// Hashes and transfers selected video in bounded chunks without retaining it.
  Future<String> importVideoFile(XFile file) async {
    final extension = _themeAssetExtension(_themeAssetFileName(file));
    final length = await file.length();
    if (length == 0) throw StateError('Theme video is empty');
    final digest = await sha256.bind(_readFileChunks(file, length)).first;
    final directory = await _runtimeStorage.themeAssetsDirPath();
    final storagePath = '$directory/${digest.toString().substring(0, 16)}.$extension';
    await _runtimeStorage.writeBytesStream(
      path: storagePath,
      expectedByteLength: length,
      bytes: _readFileChunks(file, length),
    );
    return storagePath;
  }

  /// Imports a selected static asset through the checked byte importer.
  Future<ThemeAssetImport> importFile(XFile file) async => importBytes(
    bytes: await file.readAsBytes(), fileName: _themeAssetFileName(file),
  );

  /// Bounds the requested slice too, since browser XFile.openRead materializes its range.
  static Stream<Uint8List> _readFileChunks(XFile file, int length) async* {
    for (var offset = 0; offset < length; offset += _chunkBytes) {
      final end = offset + _chunkBytes;
      yield* file.openRead(offset, end < length ? end : length);
    }
  }

  /// Imports prepared bytes into the runtime theme asset pool.
  Future<ThemeAssetImport> importBytes({
    required Uint8List bytes,
    required String fileName,
  }) async {
    final requestStack = StackTrace.current;
    var reference = fileName;
    var kind = ThemeAssetFailureKind.read;
    try {
      if (bytes.isEmpty) {
        kind = ThemeAssetFailureKind.empty;
        throw StateError('Theme asset is empty: $fileName');
      }
      final extension = _themeAssetExtension(fileName);
      final directory = await _runtimeStorage.themeAssetsDirPath();
      final digest = sha256.convert(bytes).toString().substring(0, 16);
      final storagePath = '$directory/$digest.$extension';
      reference = storagePath;
      await _runtimeStorage.writeBytesStream(
        path: storagePath,
        expectedByteLength: bytes.length,
        bytes: Stream<Uint8List>.fromIterable(_chunks(bytes)),
      );
      return ThemeAssetImport(storagePath: storagePath, bytes: bytes, fileName: fileName);
    } catch (error, stack) {
      throw ThemeAssetFailure.capture(
        reference: reference,
        stage: ThemeAssetStage.importAsset,
        kind: kind,
        cause: error,
        originalStackTrace: stack,
        requestStackTrace: requestStack,
        byteLength: bytes.length,
      );
    }
  }

  /// Reads an original image once for full-size display or recropping.
  @override
  Future<Uint8List> readBytes(String storagePath) async {
    final requestStack = StackTrace.current;
    var kind = ThemeAssetFailureKind.read;
    try {
      final bytes = await _runtimeStorage.readBytes(path: storagePath);
      if (bytes == null) {
        kind = ThemeAssetFailureKind.missing;
        throw StateError('Theme asset is missing: $storagePath');
      }
      if (bytes.isEmpty) {
        kind = ThemeAssetFailureKind.empty;
        throw StateError('Theme asset is empty: $storagePath');
      }
      return bytes;
    } catch (error, stack) {
      throw ThemeAssetFailure.capture(
        reference: storagePath,
        stage: ThemeAssetStage.read,
        kind: kind,
        cause: error,
        originalStackTrace: stack,
        requestStackTrace: requestStack,
        byteLength: 0,
      );
    }
  }
}

/// Requests only the compressed preview from the runtime storage owner.
class _ThemeThumbnailResolver implements ThemeAssetResolver {
  const _ThemeThumbnailResolver(this.storage);

  final GeneratedRepositoryRuntimeStorageRepositoryCoreProxy storage;

  /// Transfers one binary thumbnail without a Base64 copy of the source.
  @override
  Future<Uint8List> readBytes(String reference) =>
      storage.readImageThumbnail(path: reference);
}

class ThemeAssetImage extends StatelessWidget {
  /// Creates an image widget backed by a runtime theme asset.
  const ThemeAssetImage({
    super.key,
    required this.storagePath,
    required this.fit,
  });

  final String storagePath;
  final BoxFit fit;

  @override
  Widget build(BuildContext context) {
    final scoped = ThemeAssetScope.of(context);
    final ratio = MediaQuery.devicePixelRatioOf(context);
    return LayoutBuilder(
      builder: (context, constraints) => ResolvedThemeImage(
        resolver: scoped,
        reference: storagePath,
        fit: fit,
        decodeSize: Size(
          (constraints.maxWidth * ratio / 64).ceilToDouble() * 64,
          (constraints.maxHeight * ratio / 64).ceilToDouble() * 64,
        ),
      ),
    );
  }
}

/// Returns the selected file name used for theme asset validation.
String _themeAssetFileName(XFile file) {
  final name = file.name.trim();
  if (name.isEmpty) {
    throw StateError('theme asset file name is empty');
  }
  return name;
}

/// Returns a checked lower-case extension for one theme asset name.
String _themeAssetExtension(String fileName) {
  final normalized = fileName.replaceAll('\\', '/');
  final slashIndex = normalized.lastIndexOf('/');
  final baseName = normalized.substring(slashIndex + 1).toLowerCase();
  final dotIndex = baseName.lastIndexOf('.');
  if (dotIndex <= 0 || dotIndex == baseName.length - 1) {
    throw StateError('theme asset extension is missing: $fileName');
  }
  final extension = baseName.substring(dotIndex + 1);
  const supportedExtensions = <String>{
    'jpg',
    'jpeg',
    'png',
    'svg',
    'webp',
    'bmp',
    'gif',
    'mp4',
    'mov',
    'm4v',
    'webm',
    'mkv',
    'avi',
    'ttf',
    'otf',
    'ttc',
  };
  if (!supportedExtensions.contains(extension)) {
    throw StateError('theme asset extension is not supported: $extension');
  }
  return extension;
}
