// ignore_for_file: file_names

import 'dart:convert';
import 'dart:developer' as developer;

import 'package:crypto/crypto.dart';
import 'package:flutter/foundation.dart';

import '../proxy/generated/CoreProxyClients.g.dart';

/// Transfers development packages through the authenticated VM service.
class PluginHotReload {
  static final revision = ValueNotifier<int>(0);
  static bool _registered = false;

  /// Uses the same bounded VFS transfer as the package picker.
  static Stream<Uint8List> _chunks(Uint8List bytes) async* {
    const size = 256 * 1024;
    for (var offset = 0; offset < bytes.length; offset += size) {
      final end = offset + size;
      yield Uint8List.sublistView(
        bytes,
        offset,
        end > bytes.length ? bytes.length : end,
      );
    }
  }

  /// Publishes through Core so the install record, live registry and resources agree.
  static Future<Map<String, Object>> _install(
    GeneratedCoreProxyClients clients,
    String name,
    String encoded,
    String? digest,
  ) async {
    final bytes = base64Decode(encoded);
    if (digest == null || sha256.convert(bytes).toString() != digest) {
      throw StateError('Incomplete development package upload');
    }
    final files = clients.servicesFileSelectionService;
    final manager = clients.application.packageManager();
    final path = await files.createFile(fileName: name);
    try {
      await files.writeFile(
        path: path,
        expectedByteLength: bytes.length,
        bytes: _chunks(bytes),
      );
      final result = await manager.addPackageFileFromExternalStorageResult(
        filePath: path,
      );
      final runtime = await manager.getToolPkgContainerRuntime(
        containerPackageName: result.packageName,
      );
      if (runtime == null || runtime.sourcePath != result.storedPath) {
        throw StateError('Core did not activate the imported ToolPkg');
      }
      final active = await manager.readToolPkgArchiveBytes(
        packageName: result.packageName,
      );
      if (!listEquals(bytes, active)) {
        throw StateError('Active ToolPkg differs from the development build');
      }
      revision.value += 1;
      return {
        'ok': true,
        'package': runtime.packageName,
        'version': runtime.version,
        'sha256': digest,
      };
    } finally {
      await files.deleteFile(path: path);
    }
  }

  /// Registers a debug-only endpoint using the runtime storage host.
  static void register(GeneratedCoreProxyClients clients) {
    if (!kDebugMode || _registered) return;
    _registered = true;
    final uploads = <String, StringBuffer>{};
    developer.registerExtension('ext.operit.reloadPlugins', (
      method,
      args,
    ) async {
      try {
        final action = args['action'];
        final name = args['name'];
        switch (action) {
          case 'install':
            if (uploads.length != 1 ||
                name == null ||
                !name.endsWith('.toolpkg') ||
                !uploads.containsKey(name)) {
              throw ArgumentError('Expected one named ToolPkg upload');
            }
            final encoded = uploads.remove(name)!.toString();
            final receipt = await _install(
              clients,
              name,
              encoded,
              args['sha256'],
            );
            return developer.ServiceExtensionResponse.result(
              jsonEncode(receipt),
            );
          case 'begin':
            uploads.clear();
          case 'chunk':
            if (name == null ||
                !RegExp(r'^[a-zA-Z0-9_.-]+\.(js|toolpkg)$').hasMatch(name)) {
              throw ArgumentError('Invalid package file name');
            }
            uploads.putIfAbsent(name, StringBuffer.new).write(args['content']!);
          case 'commit':
            if (uploads.isEmpty) throw StateError('No packages uploaded');
            final manager = clients.application.packageManager();
            final root = await clients.repositoryRuntimeStorageRepository
                .externalPackagesDirPath();
            for (final entry in uploads.entries) {
              await clients.repositoryRuntimeStorageRepository.writeBase64(
                path: '$root/${entry.key}',
                base64Content: entry.value.toString(),
              );
            }
            await manager.loadAvailablePackages();
            uploads.clear();
            revision.value += 1;
          default:
            throw ArgumentError('Unknown hot reload action');
        }
        return developer.ServiceExtensionResponse.result(
          jsonEncode({'ok': true, 'verifiedToolPkgImport': true}),
        );
      } catch (error) {
        uploads.clear();
        return developer.ServiceExtensionResponse.error(
          developer.ServiceExtensionResponse.extensionError,
          error.toString(),
        );
      }
    });
  }
}
