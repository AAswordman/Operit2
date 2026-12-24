// ignore_for_file: file_names

import 'dart:convert';
import 'package:file_selector/file_selector.dart' show XTypeGroup;
import 'package:operit_folder_access/operit_folder_access.dart';
import '../logging/ClientLogger.dart';
import '../proxy/generated/CoreProxyClients.g.dart';
import '../proxy/generated/CoreProxyModels.g.dart';
import '../backup/ChatBackupDirectoryStorage.dart';

/// Uses platform directory selection and the project's persistent VFS mounts.
class MountedChatBackupDirectoryStorage implements PersistentDirectoryStorage {
  /// Binds backup I/O to the local runtime's existing external mount facilities.
  const MountedChatBackupDirectoryStorage(this.clients);
  final GeneratedCoreProxyClients clients;

  /// Selects local storage through the Host and registers its authorized source.
  @override
  Future<PersistentDirectory?> select() async {
    final source = await OperitFolderAccess.pickLocalDirectory();
    if (source == null) return null;
    final path = await clients.servicesFileSelectionService.mountDirectory(
      sourceJson: jsonEncode({
        'namespace': source.namespace,
        'backend': source.backend,
        'root': source.root,
        'name': source.name,
      }),
    );
    return PersistentDirectory(path: path, label: source.name);
  }

  /// Verifies listing and probe file writing, reading and deletion through VFS.
  @override
  Future<void> check(PersistentDirectory directory) async {
    await clients.servicesChatBackupDirectoryService.checkDirectory(
      directory: directory.path,
    );
  }

  /// Copies the database through the runtime's filesystem Host.
  @override
  Future<ChatBackupSnapshot> create(
    PersistentDirectory directory,
    String name,
  ) => clients.servicesChatBackupDirectoryService.createBackup(
    directory: directory.path,
    name: name,
  );

  /// Enumerates direct filenames through the selected resource backend.
  @override
  Future<List<String>> list(PersistentDirectory directory) => clients
      .servicesChatBackupDirectoryService
      .listBackups(directory: directory.path);

  /// Streams one document through the registered picker without mounting its parent.
  @override
  Future<String?> pickBackup() async {
    final input = await SelectedFileInput.pickSnapshot(
      acceptedTypeGroups: const [
        XTypeGroup(label: 'Operit SQLite', extensions: ['sqlite', 'gz']),
      ],
    );
    if (input == null) return null;
    final files = clients.servicesFileSelectionService;
    String? path;
    try {
      try {
        final size = input.byteLength;
        if (size == null) throw const FormatException('Unknown backup size');
        path = await files.createFile(fileName: input.name);
        await files.writeFile(
          path: path,
          expectedByteLength: size,
          bytes: input.chunks(),
        );
      } finally {
        await input.close();
      }
      return path;
    } catch (_) {
      if (path != null) await discard(path);
      rethrow;
    }
  }

  /// Copies a mounted backup once before previewing it.
  @override
  Future<String> stage(PersistentDirectory directory, String name) => clients
      .servicesChatBackupDirectoryService
      .stageBackup(directory: directory.path, name: name);

  /// Reads the chat and message totals from the staged copy.
  @override
  Future<ChatBackupPreview> inspect(String path) =>
      clients.servicesChatBackupDirectoryService.inspectBackup(path: path);

  /// Commits the exact selection shown in the confirmation dialog.
  @override
  Future<void> restore(String path, ChatBackupPreview preview) =>
      clients.application.restoreChatDatabase(path: path, preview: preview);

  /// Deletes a private selection without touching the external backup.
  @override
  Future<void> discard(String path) async {
    try {
      await clients.servicesFileSelectionService.deleteFile(path: path);
    } catch (error, stack) {
      ClientLogger.e(
        'Cannot release staged backup',
        tag: 'ChatBackup',
        error: error,
        stackTrace: stack,
      );
    }
  }

  /// Removes a file selected by the application's retention policy.
  @override
  Future<void> remove(PersistentDirectory directory, String name) => clients
      .servicesChatBackupDirectoryService
      .removeBackup(directory: directory.path, name: name);
}
