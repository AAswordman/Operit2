// ignore_for_file: file_names

import '../proxy/generated/CoreProxyModels.g.dart';

/// A user-selected external folder registered in the runtime's persistent mount catalog.
class PersistentDirectory {
  /// Stores the VFS mount path and the selected folder's display name.
  const PersistentDirectory({required this.path, required this.label});

  final String path;
  final String label;
}

/// Owns selection, authorization checks and publication outside application storage.
abstract class PersistentDirectoryStorage {
  /// Selects a directory, returning null when the user cancels.
  Future<PersistentDirectory?> select();

  /// Verifies directory listing and probe file writing, reading and deletion.
  Future<void> check(PersistentDirectory directory);

  /// Copies the complete database file to the selected folder.
  Future<ChatBackupSnapshot> create(PersistentDirectory directory, String name);

  /// Lists direct regular filenames without including subdirectories.
  Future<List<String>> list(PersistentDirectory directory);

  /// Copies one picked database file to private storage, or returns null on cancellation.
  Future<String?> pickBackup();

  /// Copies a mounted file to the same private selection area.
  Future<String> stage(PersistentDirectory directory, String name);

  /// Validates the staged file and summarizes its contents.
  Future<ChatBackupPreview> inspect(String path);

  /// Replaces the database with the confirmed selection.
  Future<void> restore(String path, ChatBackupPreview preview);

  /// Releases a private copy after confirmation, cancellation or failure.
  Future<void> discard(String path);

  /// Removes one direct child file owned by the backup service.
  Future<void> remove(PersistentDirectory directory, String name);
}
